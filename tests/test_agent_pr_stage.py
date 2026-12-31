"""Exercise the stage commands through the real envelope and saved-request boundary."""

from __future__ import annotations

import base64
import importlib.util
import json
import sys
import unittest
from copy import deepcopy
from itertools import product
from pathlib import Path
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[1] / "scripts" / "agent-command-broker.py"
SPEC = importlib.util.spec_from_file_location("agent_pr_stage_broker", SCRIPT)
assert SPEC is not None
assert SPEC.loader is not None
broker = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = broker
SPEC.loader.exec_module(broker)

REPO = broker.get_repo()
OWNER = broker.get_owner()
BOT = {"name": broker.get_bot_name(), "email": broker.get_bot_email()}
HEAD = "d" * 40
BRANCH = "work/issue-362"
MILESTONE = {"number": 3, "state": "open"}
PR_BODY = """## Issue
Closes #362

## Claim
- Branch: `work/issue-362`

## Changed paths
- `src/a.py`

## Tests
pass

## Rollback
revert

## SSO impact
none

## Coordination
none
"""


class StageAPI:
    """Every write outside the exact stage operation and its receipts fails the test."""

    def __init__(self, *, draft=True):
        self.source = {
            "state": "open",
            "number": 362,
            "milestone": dict(MILESTONE),
            "body": "## Scope ownership\nExclusive:\n- `src/a.py`\nShared: none\n",
        }
        self.pr = {
            "number": 99,
            "node_id": "live-node",
            "state": "open",
            "draft": draft,
            "base": {"repo": {"full_name": REPO}, "ref": "main", "sha": "a" * 40},
            "head": {"repo": {"full_name": REPO}, "ref": BRANCH, "sha": HEAD},
            "user": {"login": BOT["name"], "type": "Bot"},
            "title": "Fix a (#362)",
            "body": PR_BODY,
            "milestone": dict(MILESTONE),
            "changed_files": 1,
            "commits": 1,
        }
        self.branch_head = HEAD
        self.files = {"src/a.py"}
        self.file_rows = None
        self.commits = [
            {"sha": HEAD, "commit": {"author": dict(BOT), "committer": dict(BOT)}}
        ]
        self.main = "a" * 40
        self.others = []
        self.owner = {}
        self.comments = []
        self.posts = []
        self.comment = {}
        self.response_error = None
        self.reviewers = [] if draft else [OWNER]
        self.reviews = []
        self.review_error = None

    def event(self, operation="pr.mark_ready", **fields):
        number = self.source["number"]
        payload = {
            "version": 2,
            "operation": operation,
            "issue": number,
            "pr_number": 99,
            "expected_head_sha": HEAD,
            **fields,
        }
        encoded = (
            base64.urlsafe_b64encode(json.dumps(payload).encode()).decode().rstrip("=")
        )
        self.comment = {
            "id": 11 + len(self.comments),
            "user": {"login": OWNER},
            "author_association": "OWNER",
            "issue_url": f"https://api.github.com/repos/{REPO}/issues/{number}",
            "body": broker.PREFIX
            + broker.HIDDEN_PREFIX
            + encoded
            + broker.HIDDEN_SUFFIX,
        }
        self.comments.append(self.comment)
        self.source["comments"] = len(self.comments)
        return {"issue": deepcopy(self.source), "comment": deepcopy(self.comment)}

    def main_sha(self):
        return self.main

    def add_other(self):
        other = deepcopy(self.pr)
        other.update(number=100, node_id="other")
        other["head"].update(ref="work/issue-363", sha="b" * 40)
        self.others.append(other)
        self.source["body"] += "\nCoordination-Exception: #363\n"
        self.owner = {
            "number": 363,
            "state": "open",
            "body": "## Scope ownership\nExclusive:\n- `src/a.py`\n\nCoordination-Exception: #362\n",
        }

    def prepare(self, operation="pr.mark_ready"):
        cmd = broker.from_event(self.event(operation))
        extra = broker._preflight_command(self, cmd)
        return json.loads(json.dumps(broker._saved_command(cmd, extra)))

    def execute(self, saved):
        return broker.execute_command(
            self, *broker._command_from_saved(saved), stage_plan=saved.get("stage_plan")
        )

    def issue(self, number):
        if number == self.source["number"]:
            return deepcopy(self.source)
        if number == 363:
            return deepcopy(self.owner)
        raise AssertionError(number)

    def get(self, path):
        if path.startswith("/issues/comments/"):
            return deepcopy(
                next(c for c in self.comments if str(c["id"]) == path.rsplit("/", 1)[1])
            )
        if path.startswith(
            f"/issues/{self.source['number']}/comments?per_page=100&page="
        ):
            start = 100 * (int(path.split("=")[-1]) - 1)
            return deepcopy(self.comments[start : start + 100])
        if path == "/pulls/100":
            return deepcopy(self.others[0])
        if path == "/pulls/99":
            return deepcopy(self.pr)
        if path == "/pulls/99/requested_reviewers":
            return {"users": [{"login": name} for name in self.reviewers]}
        raise AssertionError(path)

    def pages(self, path):
        if path == "/pulls?state=open":
            return deepcopy([self.pr, *self.others])
        if path in ("/pulls/99/files", "/pulls/100/files"):
            if self.file_rows is not None:
                return deepcopy(self.file_rows)
            return [{"filename": path, "status": "modified"} for path in self.files]
        if path == "/pulls/99/commits":
            return deepcopy(self.commits)
        if path == "/pulls/99/reviews":
            return deepcopy(self.reviews)
        raise AssertionError(path)

    def branch_sha(self, branch):
        if branch == self.pr["head"]["ref"]:
            return self.branch_head
        raise AssertionError(branch)

    pull_files = broker.GH.pull_files

    def post(self, path, payload):
        self.posts.append((path, deepcopy(payload)))
        if path == f"/issues/{self.source['number']}/comments":
            row = {
                "id": 11 + len(self.comments),
                "user": {"login": BOT["name"], "type": "Bot"},
                "issue_url": self.comment["issue_url"],
                "body": payload["body"],
            }
            self.comments.append(row)
            self.source["comments"] += 1
            if self.response_error == "lost-reservation" or (
                self.response_error == "lost-receipt"
                and "BOT BROKER STAGE" in payload["body"]
            ):
                raise broker.BrokerError("receipt response lost")
            return deepcopy(row)
        if path == "/pulls/99/requested_reviewers" and payload == {
            "reviewers": [OWNER]
        }:
            if self.review_error == "refused":
                raise broker.BrokerError("HTTP 422")
            if self.review_error != "absent":
                self.reviewers.append(OWNER)
            if self.review_error == "lost":
                raise broker.BrokerError("stored then disconnected")
            return {}
        if path != "https://api.github.com/graphql":
            raise AssertionError(path)
        if self.response_error == "transport":
            raise broker.BrokerError("disconnected")
        if self.response_error == "graphql":
            return {"errors": [{"message": "denied"}], "data": None}
        draft = "convertPullRequestToDraft" in payload["query"]
        if self.response_error != "unchanged":
            self.pr["draft"] = draft
        if self.response_error == "lost-reply":
            raise broker.BrokerError("stored then disconnected")
        if self.response_error == "moved":
            self.branch_head = "b" * 40
        result = {
            "id": "live-node",
            "number": 99,
            "state": "OPEN",
            "headRefOid": HEAD,
            "isDraft": draft,
        }
        if isinstance(self.response_error, dict):
            result.update(self.response_error)
        return {"data": {"change": {"pullRequest": result}}}


class TestStageCommands(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.dict(broker.os.environ, {"GITHUB_RUN_ATTEMPT": "1"}))

    def test_ready_then_draft_and_repeated_commands(self):
        api = StageAPI()
        for operation, mutation, draft in (
            ("pr.mark_ready", "markPullRequestReadyForReview", False),
            ("pr.mark_draft", "convertPullRequestToDraft", True),
        ):
            with self.subTest(operation=operation):
                api.posts.clear()
                saved = api.prepare(operation)
                self.assertEqual(api.posts, [])
                self.assertIn(HEAD, api.execute(saved))
                self.assertIs(api.pr["draft"], draft)
                paths = [path for path, _ in api.posts]
                expected = [
                    "/issues/362/comments",
                    "https://api.github.com/graphql",
                    "/issues/362/comments",
                ]
                if not draft:
                    expected.insert(2, "/pulls/99/requested_reviewers")
                self.assertEqual(paths, expected)
                mutation_body = api.posts[1][1]
                self.assertEqual(mutation_body["variables"], {"id": "live-node"})
                self.assertIn(
                    f"change: {mutation}(input: {{pullRequestId: $id}})",
                    mutation_body["query"],
                )
                self.assertIn(HEAD, api.posts[-1][1]["body"])
                api.posts.clear()
                self.assertIn("already", api.execute(saved))
                self.assertEqual(api.posts, [])

    def test_closed_schema_and_issue_binding(self):
        api = StageAPI()
        for fields in (
            {"pr_number": 0},
            {"pr_number": True},
            {"pr_number": "99"},
            {"issue": 363},
            {"issue": False},
            {"expected_head_sha": "a" * 39},
            {"expected_head_sha": "A" * 40},
            {"expected_head_sha": 10**39},
            {"node_id": "another"},
            {"draft": True},
            {"query": "arbitrary"},
            {"operation": "pr.toggle"},
        ):
            with self.subTest(fields=fields), self.assertRaises(broker.BrokerError):
                broker.from_event(api.event(**fields))

    def test_both_directions_require_live_owner_and_original_comment(self):
        for op in ("pr.mark_ready", "pr.mark_draft"):
            for edit in (
                {"body": broker.PREFIX + "{}"},
                {"author_association": "MEMBER"},
                {"user": {"login": "someone-else"}},
                {"issue_url": "https://api.github.com/repos/x/y/issues/362"},
            ):
                with self.subTest(op=op, edit=edit):
                    api = StageAPI(draft=op == "pr.mark_ready")
                    saved = api.prepare(op)
                    api.comment.update(edit)
                    with self.assertRaises(broker.BrokerError):
                        api.execute(saved)
                    self.assertEqual(api.posts, [])

    def test_saved_operation_cannot_reverse_the_comment(self):
        api = StageAPI()
        saved = api.prepare()
        saved["payload"]["operation"] = "pr.mark_draft"
        with self.assertRaises(broker.BrokerError):
            api.execute(saved)
        self.assertEqual(api.posts, [])

    def test_revalidate_identity_and_head_even_on_no_op(self):
        changes = [
            lambda a: a.source.update(state="closed"),
            lambda a: a.pr.update(state="closed"),
            lambda a: a.pr.update(user={"login": OWNER, "type": "User"}),
            lambda a: a.pr["base"].update(ref="release"),
            lambda a: a.pr["base"].update(repo={"full_name": "elsewhere/repo"}),
            lambda a: a.pr["head"].update(repo={"full_name": "fork/repo"}),
            lambda a: a.pr["head"].update(ref="work/issue-363"),
            lambda a: a.pr["head"].update(sha="e" * 40),
            lambda a: setattr(a, "branch_head", "c" * 40),
            lambda a: a.pr.update(body=PR_BODY.replace("#362", "#363")),
            lambda a: a.pr.update(node_id=""),
            lambda a: a.pr.update(draft=None),
            lambda a: a.pr.update(number=100),
            lambda a: a.others.append(dict(a.pr, number=100)),
        ]
        for op in ("pr.mark_ready", "pr.mark_draft"):
            for index, edit in enumerate(changes):
                with self.subTest(op=op, case=index):
                    api = StageAPI(draft=False)
                    saved = api.prepare(op)
                    edit(api)
                    with self.assertRaises(broker.BrokerError):
                        api.execute(saved)
                    self.assertEqual(api.posts, [])

    def test_promotion_requires_complete_identity_scope_and_parity(self):
        changes = [
            lambda a: a.pr.update(milestone={"number": 7}),
            lambda a: a.source.update(milestone=None),
            lambda a: a.pr.update(body=PR_BODY.replace("## Tests", "## Notes")),
            lambda a: a.files.clear(),
            lambda a: a.pr.update(changed_files=2),
            lambda a: setattr(a, "files", {"outside.py"}),
            lambda a: a.pr.update(commits=None),
            lambda a: a.pr.update(commits=2),
            lambda a: a.commits[0].update(sha="a" * 40),
            lambda a: a.commits[0]["commit"]["author"].update(name="someone-else"),
            lambda a: a.commits[0]["commit"]["committer"].update(
                email="other@example.org"
            ),
            lambda a: a.others.append({"number": 100, "head": {"ref": "other"}}),
        ]
        for index, edit in enumerate(changes):
            with self.subTest(case=index):
                api = StageAPI()
                edit(api)
                with self.assertRaises(broker.BrokerError):
                    api.prepare()
                self.assertEqual(api.posts, [])
                api.pr["draft"] = False
                api.execute(api.prepare("pr.mark_draft"))
                self.assertIs(api.pr["draft"], True)

    def test_rename_requires_both_paths_and_counts_as_one_file(self):
        api = StageAPI()
        rename = {
            "filename": "src/a.py",
            "status": "renamed",
            "previous_filename": "src/old.py",
        }
        api.file_rows = [rename]
        with self.assertRaisesRegex(broker.BrokerError, "scope"):
            api.prepare()
        api.source["body"] = api.source["body"].replace("src/a.py", "src/**")
        api.execute(api.prepare())
        self.assertIs(api.pr["draft"], False)
        self.assertEqual(api.pull_files(99), {"src/a.py", "src/old.py"})

    def test_incomplete_or_duplicate_file_rows_stop_promotion(self):
        row = {"filename": "src/a.py", "status": "modified"}
        for rows in (
            [row, row],
            [row, None],
            [row | {"status": "renamed"}],
            [{"filename": []}],
        ):
            with self.subTest(rows=rows):
                api = StageAPI()
                api.file_rows = rows
                with self.assertRaises(broker.BrokerError):
                    api.prepare()
                self.assertEqual(api.posts, [])

    def test_branch_or_metadata_can_move_during_scope_check(self):
        for field in ("branch", "scope", "pr", "comment"):
            api = StageAPI()
            saved = api.prepare()

            def during_check(number, *, expected_count, api=api, field=field):
                if field == "branch":
                    api.branch_head = "1" * 40
                elif field == "scope":
                    api.source["body"] += "\nEdited"
                elif field == "pr":
                    api.pr["title"] += " (edited)"
                else:
                    api.comment["author_association"] = "MEMBER"
                return api.files

            with (
                self.subTest(field=field),
                patch.object(api, "pull_files", during_check),
            ):
                with self.assertRaises(broker.BrokerError):
                    api.execute(saved)
                self.assertEqual(api.posts, [])

    def test_ambiguous_or_incorrect_results_are_never_replayed_or_announced(self):
        for error in (
            "graphql",
            "transport",
            "unchanged",
            "moved",
            {"id": "other"},
            {"number": 100},
            {"state": "CLOSED"},
            {"headRefOid": "a" * 40},
            {"isDraft": True},
        ):
            with self.subTest(error=error):
                api = StageAPI()
                api.response_error = error
                with self.assertRaisesRegex(broker.BrokerError, "unconfirmed"):
                    api.execute(api.prepare())
                self.assertEqual(
                    [path for path, _ in api.posts],
                    ["/issues/362/comments", "https://api.github.com/graphql"],
                )

    def test_planning_queue_is_not_an_implementation_issue(self):
        api = StageAPI()
        api.source["number"] = 377
        with (
            patch.dict(broker.os.environ, {"AGENT_BROKER_PLANNING_ISSUE": "377"}),
            self.assertRaises(broker.BrokerError),
        ):
            broker.from_event(api.event())

    def test_ready_pr_without_a_verified_owner_review_is_only_partial(self):
        request = ("/pulls/99/requested_reviewers", {"reviewers": [OWNER]})
        for initial, error in product((True, False), ("absent", "refused")):
            with self.subTest(draft=initial, error=error):
                api = StageAPI(draft=initial)
                api.reviewers.clear()
                api.review_error = error
                saved = api.prepare()
                with self.assertRaisesRegex(broker.BrokerError, "Verify the owner"):
                    api.execute(saved)
                self.assertIs(api.pr["draft"], False)
                self.assertEqual(api.posts.count(request), 1)
                receipt = api.posts[-1][1]["body"]
                self.assertIn("STAGE PARTIAL", receipt)
                self.assertNotIn("SUCCESS", receipt)

                # The same command reports the same state and writes nothing.
                api.posts.clear()
                with self.assertRaisesRegex(broker.BrokerError, "Verify the owner"):
                    api.execute(saved)
                self.assertEqual(api.posts, [])

                # Someone adds the reviewer by hand.
                api.reviewers.append(OWNER)
                self.assertIn("already ready", api.execute(saved))
                self.assertEqual(api.posts, [])

    def test_fresh_command_asks_for_a_missing_review_without_a_stage_change(self):
        api = StageAPI()
        api.review_error = "absent"
        with self.assertRaises(broker.BrokerError):
            api.execute(api.prepare())
        api.review_error = None
        for expected in (
            [
                "/issues/362/comments",
                "/pulls/99/requested_reviewers",
                "/issues/362/comments",
            ],
            ["/issues/362/comments"],
        ):
            api.posts.clear()
            self.assertIn("already ready", api.execute(api.prepare()))
            self.assertEqual([path for path, _ in api.posts], expected)
            self.assertIn("SUCCESS", api.posts[-1][1]["body"])

    def test_failed_reviewer_read_is_partial_on_every_path(self):
        for initial in (True, False):
            api = StageAPI(draft=initial)
            get = api.get

            def failing(path, get=get):
                if path.endswith("/requested_reviewers"):
                    raise broker.BrokerError("GitHub GET HTTP 502")
                return get(path)

            saved = api.prepare()
            with self.subTest(draft=initial), patch.object(api, "get", failing):
                with self.assertRaisesRegex(broker.BrokerError, "Verify the owner"):
                    api.execute(saved)
                self.assertIn("STAGE PARTIAL", api.posts[-1][1]["body"])
                api.posts.clear()
                with self.assertRaisesRegex(broker.BrokerError, "Verify the owner"):
                    api.execute(saved)
                self.assertEqual(api.posts, [])

    def test_already_ready_request_is_reserved_before_the_write(self):
        request = "/pulls/99/requested_reviewers"
        for lost in ("reservation", "result", "source", "draft"):
            api = StageAPI(draft=False)
            api.reviewers.clear()
            saved = api.prepare()
            post = api.post
            receipts = []

            def losing(path, payload, api=api, post=post, lost=lost, receipts=receipts):
                result = post(path, payload)
                if path != "/issues/362/comments":
                    return result
                receipts.append(path)
                if lost == "source":
                    api.source["body"] += "\nEdited"
                    api.comment["body"] += "x"
                if lost == "draft":
                    api.pr["draft"] = True
                if len(receipts) == {"reservation": 1, "result": 2}.get(lost):
                    raise broker.BrokerError("receipt response lost")
                return result

            with self.subTest(lost=lost):
                with (
                    patch.object(api, "post", losing),
                    self.assertRaises(broker.BrokerError),
                ):
                    api.execute(saved)
                paths = [path for path, _ in api.posts]
                self.assertEqual(paths[0], "/issues/362/comments")
                self.assertEqual(paths.count(request), 1 if lost == "result" else 0)
                self.assertNotIn("SUCCESS", api.posts[0][1]["body"])

                # A repeated delivery only reads.
                api.posts.clear()
                if lost == "result":
                    self.assertIn("already ready", api.execute(saved))
                else:
                    with self.assertRaises(broker.BrokerError):
                        api.execute(saved)
                self.assertEqual(api.posts, [])

    def test_repeat_after_a_result_that_was_never_stored(self):
        for reviewers, message in (([OWNER], None), ([], "Verify the owner")):
            api = StageAPI(draft=False)
            api.reviewers.clear()
            saved = api.prepare()
            post = api.post

            def stopped(path, payload, api=api, post=post):
                if path == "/issues/362/comments" and api.posts:
                    raise broker.BrokerError("stopped before the write")
                return post(path, payload)

            with (
                patch.object(api, "post", stopped),
                self.assertRaises(broker.BrokerError),
            ):
                api.execute(saved)
            self.assertIn("Until confirmed", api.comments[-1]["body"])
            api.reviewers[:] = reviewers
            api.posts.clear()
            with self.subTest(reviewers=reviewers):
                if message is None:
                    self.assertIn("already ready", api.execute(saved))
                else:
                    with self.assertRaisesRegex(broker.BrokerError, message):
                        api.execute(saved)
                self.assertEqual(api.posts, [])

    def test_unknown_reviewer_state_sends_no_request(self):
        api = StageAPI(draft=False)
        api.reviewers.clear()
        saved = api.prepare()
        get = api.get

        def failing(path):
            if path.endswith("/requested_reviewers"):
                raise broker.BrokerError("GitHub GET HTTP 502")
            return get(path)

        with patch.object(api, "get", failing):
            for _ in range(2):
                with self.assertRaisesRegex(broker.BrokerError, "could not be read"):
                    api.execute(saved)
        self.assertEqual([path for path, _ in api.posts], ["/issues/362/comments"])
        self.assertIn("STAGE PARTIAL", api.posts[0][1]["body"])

    def test_lost_review_reply_counts_when_the_request_is_there(self):
        api = StageAPI()
        api.review_error = "lost"
        self.assertIn("marked ready", api.execute(api.prepare()))
        self.assertIn("SUCCESS", api.posts[-1][1]["body"])

    def test_owner_review_counts_for_the_same_head_only(self):
        for head, state, verified in (
            (HEAD, "CHANGES_REQUESTED", True),
            (HEAD, "PENDING", False),
            ("a" * 40, "APPROVED", False),
        ):
            api = StageAPI()
            saved = api.prepare()
            api.execute(saved)
            api.reviewers.clear()
            api.reviews = [
                {"user": {"login": OWNER}, "commit_id": head, "state": state}
            ]
            api.posts.clear()
            with self.subTest(head=head, state=state):
                if verified:
                    self.assertIn("already", api.execute(saved))
                else:
                    with self.assertRaisesRegex(broker.BrokerError, "Verify the owner"):
                        api.execute(saved)
                self.assertEqual(api.posts, [])

    def test_unverified_review_and_lost_receipt_are_both_reported(self):
        api = StageAPI()
        api.review_error = "absent"
        api.response_error = "lost-receipt"
        with self.assertRaisesRegex(broker.BrokerError, "receipt.*not verified"):
            api.execute(api.prepare())

    def test_old_intent_cannot_reverse_a_newer_command_at_the_same_head(self):
        for initial in (True, False):
            api = StageAPI(draft=initial)
            first, second = (
                ("pr.mark_ready", "pr.mark_draft")
                if initial
                else ("pr.mark_draft", "pr.mark_ready")
            )
            original = api.prepare(first)
            api.execute(original)
            api.execute(api.prepare(second))
            api.posts.clear()
            with self.assertRaisesRegex(broker.BrokerError, "supersedes"):
                api.execute(original)
            self.assertIs(api.pr["draft"], initial)
            self.assertEqual(api.posts, [])

    def test_consumed_request_cannot_replay_after_manual_change_or_lost_confirmation(
        self,
    ):
        for error in (None, "lost-reply", "lost-receipt", "lost-reservation"):
            for initial in (True, False):
                with self.subTest(error=error, draft=initial):
                    api = StageAPI(draft=initial)
                    api.response_error = error
                    saved = api.prepare("pr.mark_ready" if initial else "pr.mark_draft")
                    if error:
                        with self.assertRaises(broker.BrokerError):
                            api.execute(saved)
                    else:
                        api.execute(saved)
                    self.assertIs(
                        api.pr["draft"],
                        initial if error == "lost-reservation" else not initial,
                    )
                    api.pr["draft"] = initial
                    api.posts.clear()
                    with self.assertRaisesRegex(broker.BrokerError, "consumed"):
                        api.execute(saved)
                    self.assertEqual(api.posts, [])

    def test_no_op_intent_is_consumed_even_if_stage_later_changes(self):
        api = StageAPI(draft=False)
        saved = api.prepare()
        self.assertIn("already", api.execute(saved))
        self.assertEqual([p for p, _ in api.posts], ["/issues/362/comments"])
        api.pr["draft"] = True
        with self.assertRaisesRegex(broker.BrokerError, "consumed"):
            api.execute(saved)
        self.assertEqual(len(api.posts), 1)

    def test_newer_authorized_intent_wins_before_its_job_starts(self):
        api = StageAPI()
        saved = api.prepare()
        api.event("pr.mark_draft")
        with self.assertRaisesRegex(broker.BrokerError, "supersedes"):
            api.execute(saved)
        self.assertEqual(api.posts, [])

    def test_missing_stale_or_second_attempt_refuses_before_write(self):
        for field in ("plan", "base", "attempt", "history", "stage"):
            with self.subTest(field=field):
                api = StageAPI()
                saved = api.prepare()
                if field == "plan":
                    saved.pop("stage_plan")
                elif field == "base":
                    api.main = api.pr["base"]["sha"] = "f" * 40
                elif field == "stage":
                    api.pr["draft"] = False
                elif field == "history":
                    api.source["comments"] += 1
                with (
                    patch.dict(
                        broker.os.environ,
                        {"GITHUB_RUN_ATTEMPT": "2" if field == "attempt" else "1"},
                    ),
                    self.assertRaises(broker.BrokerError),
                ):
                    api.execute(saved)
                self.assertEqual(api.posts, [])

    def test_complete_history_spans_pages_and_rejects_omissions(self):
        api = StageAPI()
        saved = api.prepare()
        for i in range(100):
            api.comments.append(dict(api.comment, id=12 + i, body="Discussion"))
        api.source["comments"] = len(api.comments)
        self.assertIn(HEAD, api.execute(saved))
        api.pr["draft"] = True
        api.comments[-1]["id"] = api.comments[-2]["id"]
        with self.assertRaisesRegex(broker.BrokerError, "Unordered"):
            api.execute(saved)

    def test_other_pr_requires_a_complete_nonduplicated_file_list(self):
        for count in (None, True, -1, 2, 3001):
            api = StageAPI()
            api.add_other()
            api.others[0]["changed_files"] = count
            with (
                self.subTest(count=count),
                self.assertRaisesRegex(broker.BrokerError, "file list"),
            ):
                api.prepare()
            self.assertEqual(api.posts, [])

    def test_collision_requires_a_current_reciprocal_exception(self):
        api = StageAPI()
        api.add_other()
        api.owner["body"] = "## Scope ownership\nExclusive:\n- `src/a.py`\n"
        with self.assertRaisesRegex(broker.BrokerError, "collision"):
            api.prepare()
        self.assertEqual(api.posts, [])

    def test_change_after_the_reservation_stops_only_an_invalid_promotion(self):
        for change, allowed in (
            ("head", True),
            ("main", True),
            ("closed", True),
            ("reciprocal", False),
            ("collision", False),
            ("source", False),
            ("newer", False),
            ("receipt", False),
        ):
            api = StageAPI()
            api.add_other()
            if change == "collision":
                other = api.others.pop()
                api.source["body"] = api.source["body"].replace(
                    "Coordination-Exception: #363", ""
                )
            saved = api.prepare()
            post = api.post
            changed = []
            blocker = other if change == "collision" else None

            def skew(
                path,
                payload,
                api=api,
                post=post,
                change=change,
                changed=changed,
                blocker=blocker,
            ):
                result = post(path, payload)
                if changed:
                    return result
                changed.append(path)
                if change == "head":
                    api.others[0]["head"]["sha"] = "e" * 40
                elif change == "main":
                    api.main = "f" * 40
                elif change == "closed":
                    api.others.clear()
                elif change == "reciprocal":
                    api.owner["body"] = api.owner["body"].replace(
                        "Coordination-Exception: #362", ""
                    )
                elif change == "collision":
                    api.others.append(blocker)
                elif change == "source":
                    api.source["body"] += "\nChanged"
                elif change == "newer":
                    api.event("pr.mark_draft")
                else:
                    api.comments[-1]["user"]["login"] = "untrusted"
                return result

            with self.subTest(change=change), patch.object(api, "post", skew):
                if allowed:
                    api.execute(saved)
                    self.assertFalse(api.pr["draft"])
                    continue
                with self.assertRaisesRegex(broker.BrokerError, "keeps its stage"):
                    api.execute(saved)
                self.assertEqual(
                    [p for p, _ in api.posts], ["/issues/362/comments"] * 2
                )
                self.assertIn(
                    "before the stage change was sent", api.posts[1][1]["body"]
                )
                self.assertTrue(api.pr["draft"])

    def test_pr_that_moves_or_closes_during_the_scan_is_read_again(self):
        for state in ("open", "closed"):
            api = StageAPI()
            api.add_other()
            saved = api.prepare()
            get = api.get

            def moved(path, api=api, get=get, state=state):
                if path == "/pulls/100":
                    api.others[0]["head"]["sha"] = "e" * 40
                    row = get(path) | {"state": state}
                    if state == "closed":
                        api.others.clear()
                    return row
                return get(path)

            with self.subTest(state=state), patch.object(api, "get", moved):
                api.execute(saved)
                self.assertFalse(api.pr["draft"])

    def test_forks_do_not_block_stage_changes(self):
        for operation, repo in product(
            ("pr.mark_ready", "pr.mark_draft"), ({"full_name": "someone/fork"}, None)
        ):
            api = StageAPI(draft=operation == "pr.mark_ready")
            api.add_other()
            api.others[0]["head"].update(ref=BRANCH, repo=repo)
            api.others[0]["changed_files"] = 1
            pages = api.pages

            def other_files(path, pages=pages):
                if path == "/pulls/100/files":
                    return [{"filename": "docs/z.md", "status": "added"}]
                return pages(path)

            with (
                self.subTest(operation=operation, repo=repo),
                patch.object(api, "pages", other_files),
            ):
                api.execute(api.prepare(operation))
                self.assertIs(api.pr["draft"], operation == "pr.mark_draft")

    def test_type_change_counts_as_one_path(self):
        api = StageAPI()
        rows = [
            {"filename": "src/a.py", "status": "removed"},
            {"filename": "src/a.py", "status": "added"},
        ]
        for order in (rows, rows[::-1]):
            api.file_rows = order
            self.assertEqual({"src/a.py"}, api.pull_files(99, expected_count=1))
        api.file_rows = [*rows, rows[0]]
        with self.assertRaisesRegex(broker.BrokerError, "Duplicate"):
            api.pull_files(99, expected_count=1)

    def test_lost_receipt_does_not_lose_the_review_request(self):
        api = StageAPI()
        api.response_error = "lost-receipt"
        with self.assertRaisesRegex(broker.BrokerError, "issue receipt"):
            api.execute(api.prepare())
        self.assertIn("/pulls/99/requested_reviewers", [p for p, _ in api.posts])

    def test_receipt_from_an_unrelated_user_has_no_authority(self):
        api = StageAPI()
        saved = api.prepare()
        api.comments.append(
            dict(api.comment, id=12, user={"login": "other"}, body=broker.STAGE_RECEIPT)
        )
        api.source["comments"] += 1
        api.execute(saved)
        self.assertFalse(api.pr["draft"])

    def test_main_may_move_but_the_target_base_may_not(self):
        api = StageAPI()
        saved = api.prepare()
        api.main = "f" * 40
        api.execute(saved)
        self.assertFalse(api.pr["draft"])
        api = StageAPI()
        saved = api.prepare()
        api.pr["base"]["sha"] = "f" * 40
        with self.assertRaisesRegex(broker.BrokerError, "stale"):
            api.execute(saved)
        self.assertEqual(api.posts, [])

    def test_new_pr_during_validation_and_duplicate_rows_fail_closed(self):
        for change in ("new", "duplicate"):
            api = StageAPI()
            api.add_other()
            saved = api.prepare()
            if change == "new":
                api.others.append(
                    dict(
                        api.others[0],
                        number=101,
                        head=api.others[0]["head"] | {"ref": BRANCH},
                    )
                )
            else:
                api.others.append(api.others[0])
            with self.subTest(change=change), self.assertRaises(broker.BrokerError):
                api.execute(saved)
            self.assertEqual(api.posts, [])

    def test_commit_count_requires_distinct_full_object_ids_and_the_head(self):
        for other in (HEAD, None, "", "a" * 39, "Z" * 40, 1, [], "a" * 41):
            api = StageAPI()
            api.pr["commits"] = 2
            second = deepcopy(api.commits[0])
            if other is None:
                del second["sha"]
            else:
                second["sha"] = other
            api.commits.append(second)
            with (
                self.subTest(other=other),
                self.assertRaisesRegex(broker.BrokerError, "commit identity"),
            ):
                api.prepare()
            self.assertEqual(api.posts, [])
        api = StageAPI()
        api.pr["commits"] = 2
        api.commits.insert(0, dict(api.commits[0], sha="9" * 40))
        api.execute(api.prepare())
        self.assertFalse(api.pr["draft"])

    def test_ambiguous_file_status_or_rename_metadata_blocks_promotion(self):
        for fields in (
            {},
            {"status": "unknown"},
            {"status": None},
            {"status": []},
            {"status": "modified", "previous_filename": "outside.py"},
            {"status": "renamed", "previous_filename": "src/a.py"},
            {"status": "renamed", "previous_filename": "src/../outside.py"},
            {"status": "renamed", "previous_filename": ["outside.py"]},
            {"status": "added", "filename": "src//a.py"},
        ):
            api = StageAPI()
            api.file_rows = [{"filename": "src/a.py", **fields}]
            with self.subTest(fields=fields), self.assertRaises(broker.BrokerError):
                api.prepare()
            self.assertEqual(api.posts, [])
        api = StageAPI()
        api.file_rows = [
            {
                "filename": path,
                "status": "renamed",
                "previous_filename": "src/previous.py",
            }
            for path in ("src/a.py", "src/other.py")
        ]
        with self.assertRaisesRegex(broker.BrokerError, "rename"):
            api.pull_files(99, expected_count=2)
