"""Exercise the stage commands through the real envelope and saved-request boundary."""

from __future__ import annotations

import base64
import importlib.util
import json
import sys
import unittest
from copy import deepcopy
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
            "base": {"repo": {"full_name": REPO}, "ref": "main"},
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
        self.others = []
        self.posts = []
        self.comment = {}
        self.response_error = None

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
            "id": 11,
            "user": {"login": OWNER},
            "author_association": "OWNER",
            "issue_url": f"https://api.github.com/repos/{REPO}/issues/{number}",
            "body": broker.PREFIX
            + broker.HIDDEN_PREFIX
            + encoded
            + broker.HIDDEN_SUFFIX,
        }
        return {"issue": deepcopy(self.source), "comment": deepcopy(self.comment)}

    def prepare(self, operation="pr.mark_ready"):
        cmd = broker.from_event(self.event(operation))
        extra = broker._preflight_command(self, cmd)
        return json.loads(json.dumps(broker._saved_command(cmd, extra)))

    def execute(self, saved):
        return broker.execute_command(self, *broker._command_from_saved(saved))

    def issue(self, number):
        if number == self.source["number"]:
            return deepcopy(self.source)
        raise AssertionError(number)

    def get(self, path):
        if path == "/issues/comments/11":
            return deepcopy(self.comment)
        if path == "/pulls/99":
            return deepcopy(self.pr)
        if path == "/pulls/99/requested_reviewers":
            return {"users": [{"login": OWNER}]}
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
        raise AssertionError(path)

    def branch_sha(self, branch):
        if branch == self.pr["head"]["ref"]:
            return self.branch_head
        raise AssertionError(branch)

    pull_files = broker.GH.pull_files

    def post(self, path, payload):
        self.posts.append((path, deepcopy(payload)))
        if path == f"/issues/{self.source['number']}/comments":
            return {}
        if path == "/pulls/99/requested_reviewers" and payload == {
            "reviewers": [OWNER]
        }:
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
                expected = ["https://api.github.com/graphql"]
                if not draft:
                    expected.append("/pulls/99/requested_reviewers")
                self.assertEqual(paths, [*expected, "/issues/362/comments"])
                mutation_body = api.posts[0][1]
                self.assertEqual(mutation_body["variables"], {"id": "live-node"})
                self.assertIn(
                    f"change: {mutation}(input: {{pullRequestId: $id}})",
                    mutation_body["query"],
                )
                self.assertIn(HEAD, api.posts[-1][1]["body"])
                api.posts.clear()
                self.assertIn("already", api.execute(api.prepare(operation)))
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
                    [path for path, _ in api.posts], ["https://api.github.com/graphql"]
                )

    def test_planning_queue_is_not_an_implementation_issue(self):
        api = StageAPI()
        api.source["number"] = 377
        with (
            patch.dict(broker.os.environ, {"AGENT_BROKER_PLANNING_ISSUE": "377"}),
            self.assertRaises(broker.BrokerError),
        ):
            broker.from_event(api.event())

    def test_promotion_requests_only_the_configured_owner_and_reports_unconfirmed_request(
        self,
    ):
        api = StageAPI()
        saved = api.prepare()
        get = api.get

        def missing_request(path):
            return {"users": []} if path.endswith("/requested_reviewers") else get(path)

        with (
            patch.object(api, "get", missing_request),
            self.assertRaisesRegex(broker.BrokerError, "is ready.*Verify the owner"),
        ):
            api.execute(saved)
        self.assertIs(api.pr["draft"], False)
        self.assertEqual(
            api.posts[-1], ("/pulls/99/requested_reviewers", {"reviewers": [OWNER]})
        )
