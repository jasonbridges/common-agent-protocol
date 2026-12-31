"""Exercise transport limits and post-write evidence without any live GitHub requests."""

from __future__ import annotations

import http.client
import importlib.util
import io
import socket
import ssl
import sys
import unittest
import urllib.error
from pathlib import Path
from unittest.mock import patch

SCRIPT = Path(__file__).with_name("test_agent_command_broker.py")
SPEC = importlib.util.spec_from_file_location("ref_receipt_harness", SCRIPT)
assert SPEC is not None
assert SPEC.loader is not None
harness = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = harness
SPEC.loader.exec_module(harness)
broker = harness.broker
BRANCH = "work/issue-362"
OLD, NEW, OTHER = "f" * 40, "e" * 40, "1" * 40
TREE = "d" * 40
PARENT_TREE = "c" * 40


class TestClientBudget(unittest.TestCase):
    def setUp(self):
        self.open = self.enterContext(patch.object(broker.urllib.request, "urlopen"))
        self.pause = self.enterContext(patch.object(broker.time, "sleep"))
        self.api = broker.GH("offline")

    def test_only_transient_gets_retry_once(self):
        errors = [
            http.client.IncompleteRead(b"partial"),
            http.client.RemoteDisconnected("gone"),
            urllib.error.URLError(socket.gaierror(socket.EAI_AGAIN, "temporary")),
            urllib.error.URLError(TimeoutError()),
        ]
        for error in errors:
            with self.subTest(error=type(error).__name__):
                self.open.reset_mock()
                self.open.side_effect = [error, io.BytesIO(b'{"ok":true}')]
                self.assertEqual(broker.GH("offline").get("/pulls/99"), {"ok": True})
                self.assertEqual(self.open.call_count, 2)
                first, second = self.open.call_args_list
                self.assertEqual(first.args[0].full_url, second.args[0].full_url)
                self.assertEqual(second.args[0].get_method(), "GET")
                self.assertLessEqual(second.kwargs["timeout"], first.kwargs["timeout"])

    def test_ambiguous_and_non_json_fields_cannot_identify_objects(self):
        for raw in (
            b'{"sha":"wrong","sha":"right"}',
            b'{"tree":{"sha":"a","sha":"b"}}',
            b'{"age":NaN}',
        ):
            with self.subTest(raw=raw):
                self.open.side_effect = [io.BytesIO(raw)]
                with self.assertRaisesRegex(broker.BrokerError, "Invalid GitHub API"):
                    self.api.get("/git/commits/" + OLD)
        self.assertEqual(self.open.call_count, 3)
        self.pause.assert_not_called()

    def test_client_budget_is_shared_across_requests(self):
        self.open.side_effect = http.client.RemoteDisconnected("gone")
        for _ in range(5):
            with self.assertRaises(broker.BrokerError):
                self.api.get("/pulls/99")
        self.assertEqual(self.pause.call_count, 3)
        self.assertEqual(self.open.call_count, 8)

    def test_read_deadline_does_not_restart_after_a_transport_error(self):
        self.open.side_effect = TimeoutError()
        with (
            patch.object(broker.time, "monotonic", side_effect=[0, 29.9]),
            self.assertRaises(broker.BrokerError),
        ):
            self.api.get("/pulls/99")
        self.open.assert_called_once()
        self.pause.assert_not_called()

    def test_no_generic_mutation_retry_or_partial_body_in_errors(self):
        for method in ("POST", "PATCH", "DELETE"):
            with self.subTest(method=method):
                self.open.reset_mock()
                self.open.side_effect = http.client.IncompleteRead(
                    b"private partial response"
                )
                with self.assertRaises(broker.BrokerError) as err:
                    self.api.call(method, "/git/refs/heads/" + BRANCH, {"sha": NEW})
                self.assertNotIn("private partial response", str(err.exception))
                self.open.assert_called_once()
        self.pause.assert_not_called()

    def test_denials_tls_errors_missing_refs_and_malformed_json_are_terminal(self):
        for reply in (
            urllib.error.HTTPError(
                "https://example.invalid", 403, "forbidden", {}, io.BytesIO()
            ),
            urllib.error.URLError(ssl.SSLCertVerificationError("untrusted")),
            io.BytesIO(b"{"),
        ):
            self.open.side_effect = [reply]
            with self.assertRaises(broker.BrokerError):
                self.api.get("/pulls/99")
        self.open.side_effect = urllib.error.HTTPError(
            "https://example.invalid", 404, "missing", {}, io.BytesIO()
        )
        self.assertIsNone(self.api.get("/git/ref/heads/" + BRANCH, allow_404=True))
        self.assertEqual(self.open.call_count, 4)
        self.pause.assert_not_called()

    def test_deadline_covers_response_read_and_does_not_reissue_writes(self):
        for method in ("GET", "PATCH"):
            with self.subTest(method=method):
                self.open.reset_mock()
                self.open.side_effect = [io.BytesIO(b'{"ok":true}')]
                before = broker.signal.getsignal(broker.signal.SIGALRM)
                with (
                    patch.object(broker.time, "monotonic", side_effect=[10.0, 40.1]),
                    self.assertRaisesRegex(broker.BrokerError, "deadline"),
                ):
                    self.api.call(method, "/test")
                self.assertIs(broker.signal.getsignal(broker.signal.SIGALRM), before)
                self.assertEqual(
                    broker.signal.getitimer(broker.signal.ITIMER_REAL), (0.0, 0.0)
                )
                self.open.assert_called_once()
        self.pause.assert_not_called()

    def test_timer_interrupts_a_nonreturning_body_and_restores_handler(self):
        before = broker.signal.getsignal(broker.signal.SIGALRM)

        class SlowBody(io.BytesIO):
            def read(self, *args):
                handler = broker.signal.getsignal(broker.signal.SIGALRM)
                assert callable(handler)
                handler(broker.signal.SIGALRM, None)
                raise AssertionError("deadline was not enforced")

        self.open.side_effect = [SlowBody()]
        with self.assertRaisesRegex(broker.BrokerError, "deadline"):
            self.api.get("/pulls/99")
        self.open.assert_called_once()
        self.pause.assert_not_called()
        self.assertIs(broker.signal.getsignal(broker.signal.SIGALRM), before)
        self.assertEqual(broker.signal.getitimer(broker.signal.ITIMER_REAL), (0.0, 0.0))

    def test_does_not_replace_existing_timer_or_use_unbounded_transport(self):
        with (
            patch.object(broker.signal, "getitimer", return_value=(1.0, 0.0)),
            patch.object(broker.signal, "setitimer") as timer,
            self.assertRaisesRegex(broker.BrokerError, "deadline timer"),
        ):
            self.api.get("/pulls/99")
        timer.assert_not_called()
        self.open.assert_not_called()


class RefAPI(harness.FakeGH):
    """Script the observations after PATCH, independently of the ref stored by FakeGH."""

    def __init__(self, observations, *, lose_response=False):
        super().__init__()
        self.observations = iter(observations)
        self.lose_response = lose_response
        self.reads = []
        self.after_write = False
        self.pr = {
            "number": 99,
            "body": harness.PR_BODY,
            "state": "open",
            "head": {
                "ref": BRANCH,
                "sha": NEW,
                "repo": {"full_name": broker.get_repo()},
            },
            "base": {"ref": "main", "repo": {"full_name": broker.get_repo()}},
            "user": {"login": broker.get_bot_name(), "type": "Bot"},
        }
        self.commit = {
            "sha": NEW,
            "parents": [{"sha": OLD}],
            "commit": {
                "message": harness.work_update_payload()["commit_message"],
                "tree": {"sha": TREE},
                "author": {
                    "name": broker.get_bot_name(),
                    "email": broker.get_bot_email(),
                },
                "committer": {
                    "name": broker.get_bot_name(),
                    "email": broker.get_bot_email(),
                },
            },
        }
        self.parent_tree = {"sha": PARENT_TREE, "truncated": False, "tree": []}
        self.tree = {
            "sha": TREE,
            "truncated": False,
            "tree": [
                {
                    "path": "deploy/manifest.json",
                    "mode": "100644",
                    "type": "blob",
                    "sha": harness.TEST_SHA,
                }
            ],
        }

        self.directory = {
            "path": "deploy",
            "type": "tree",
            "mode": "040000",
            "sha": "a" * 40,
        }
        self.tree["tree"].append(dict(self.directory))
        self.parent_override = {}
        self.recheck_override = {}

    def branch_sha(self, branch):
        if not self.after_write:
            return super().branch_sha(branch)
        if branch != BRANCH:
            raise AssertionError(branch)
        self.reads.append("ref")
        observation = next(self.observations)
        if isinstance(observation, Exception):
            raise observation
        return observation

    def patch(self, path, data):
        reply = super().patch(path, data)
        if path == f"/git/refs/heads/{BRANCH}":
            if self.after_write or data != {"sha": NEW, "force": False}:
                raise AssertionError("unexpected ref mutation")
            self.after_write = True
            if self.lose_response:
                raise broker.BrokerError("lost write receipt")
        return reply

    def get(self, path, allow_404=False):
        if path == f"/git/commits/{NEW}":
            self.reads.append("commit")
            return {
                "sha": self.commit["sha"],
                "parents": self.commit["parents"],
                **self.commit["commit"],
            }
        if path.startswith("/git/commits/"):
            if self.after_write:
                self.reads.append("parent")
            return {
                **super().get(path, allow_404),
                **(self.recheck_override if self.after_write else self.parent_override),
            }
        if path == f"/git/trees/{PARENT_TREE}?recursive=1":
            self.reads.append("parent-tree")
            return self.parent_tree
        if path == f"/git/trees/{TREE}?recursive=1":
            self.reads.append("candidate-tree")
            return self.tree
        if path == "/pulls/99":
            self.reads.append("pr")
            return self.pr
        return super().get(path, allow_404)

    def update(self):
        self.branch = True
        self.branch_head = OLD
        self.pulls = [
            {
                **self.pr,
                "number": 99,
                "state": "open",
                "body": harness.PR_BODY,
                "head": {
                    "ref": BRANCH,
                    "sha": OLD,
                    "repo": {"full_name": broker.get_repo()},
                },
            }
        ]
        self.pull_file_map[99] = {"deploy/manifest.json"}
        event = harness.v2_event(harness.work_update_payload(), source_issue=362)
        self.comments[8] = event["comment"]
        cmd = broker.from_event(event)
        saved = broker._saved_command(cmd, broker._preflight_command(self, cmd))
        return broker.execute_command(self, *broker._command_from_saved(saved))


class TestReconciliation(unittest.TestCase):
    def setUp(self):
        self.pause = self.enterContext(patch.object(broker.time, "sleep"))

    def check_writes(self, api, *, success):
        self.assertEqual(sum(path == "/git/commits" for path, _ in api.posts), 1)
        self.assertEqual(
            sum(path.startswith("/git/refs/") for path, _ in api.patches), 1
        )
        self.assertEqual(
            sum(path == "/issues/362/comments" for path, _ in api.posts), int(success)
        )

    def test_creation_requires_exact_parent_and_well_formed_tree_before_writes(self):
        for wrong in (
            {"sha": OTHER, "tree": {"sha": OTHER}},
            {"sha": None},
            {"tree": None},
            {"tree": {"sha": "bad"}},
        ):
            for initial in (True, False):
                with self.subTest(initial=initial, wrong=wrong):
                    api = RefAPI([])
                    api.parent_override = wrong
                    with self.assertRaisesRegex(broker.BrokerError, "parent"):
                        if initial:
                            broker._create_initial_commit(
                                api, broker.from_event(harness.event())
                            )
                        else:
                            api.update()
                    self.assertFalse(api.after_write)
                    self.assertFalse(
                        any(
                            path in {"/git/trees", "/git/commits"}
                            for path, _ in api.posts
                        )
                    )

    def test_wrong_parent_or_unrelated_inherited_tree_cannot_confirm_a_write(self):
        for before, after in (
            ({}, {"sha": OTHER}),
            ({}, {"tree": {"sha": OTHER}}),
            ({}, {"tree": {}}),
            ({"tree": {"sha": OTHER}}, {}),
        ):
            with self.subTest(before=before, after=after):
                api = RefAPI([NEW], lose_response=True)
                api.parent_override = before
                api.recheck_override = after
                with self.assertRaisesRegex(broker.BrokerError, "unknown"):
                    api.update()
                self.check_writes(api, success=False)
                self.assertEqual(api.reads, ["ref", "commit", "parent"])

    def test_empty_missing_and_conflicting_directories_are_unconfirmed(self):
        for mutate in (
            lambda api: api.tree["tree"].append(dict(api.directory, path="empty")),
            lambda api: api.tree["tree"].pop(),
            lambda api: api.tree["tree"][-1].update(mode="100644", type="blob"),
            lambda api: api.tree["tree"][0].update(path="deploy/../manifest.json"),
        ):
            api = RefAPI([NEW], lose_response=True)
            mutate(api)
            with self.assertRaisesRegex(broker.BrokerError, "unknown"):
                api.update()
            self.check_writes(api, success=False)

    def test_acknowledged_write_and_matching_first_read_use_the_fast_path(self):
        api = RefAPI([NEW])
        self.assertIn(NEW, api.update())
        self.assertEqual(api.reads, ["ref"])
        self.pause.assert_not_called()
        self.check_writes(api, success=True)

    def test_stale_read_and_lost_response_require_matching_objects_and_pr(self):
        for observations, lost in (
            ([OLD, OLD, NEW, NEW], False),
            ([NEW, NEW], True),
            ([OLD, NEW, NEW], True),
        ):
            with self.subTest(observations=observations, lost=lost):
                api = RefAPI(observations, lose_response=lost)
                self.assertIn(NEW, api.update())
                self.assertEqual(
                    api.reads,
                    ["ref"] * (len(observations) - 1)
                    + [
                        "commit",
                        "parent",
                        "parent-tree",
                        "candidate-tree",
                        "pr",
                        "ref",
                    ],
                )
                self.check_writes(api, success=True)

    def test_conflict_read_error_or_stale_budget_never_replays_or_reports_success(self):
        for observations in (
            [OLD, OLD, OLD],
            [OLD, OTHER],
            [OTHER],
            [None],
            [broker.BrokerError("no observation")],
        ):
            with self.subTest(observations=observations):
                api = RefAPI(observations)
                with self.assertRaisesRegex(broker.BrokerError, "unconfirmed") as err:
                    api.update()
                self.assertIn(NEW, str(err.exception))
                self.assertEqual(api.reads, ["ref"] * len(observations))
                self.check_writes(api, success=False)

    def test_no_success_after_a_change_during_confirmation(self):
        api = RefAPI([OLD, NEW, OTHER])
        with self.assertRaisesRegex(broker.BrokerError, "unconfirmed"):
            api.update()
        self.assertEqual(
            api.reads,
            [
                "ref",
                "ref",
                "commit",
                "parent",
                "parent-tree",
                "candidate-tree",
                "pr",
                "ref",
            ],
        )
        self.check_writes(api, success=False)

    def test_reject_incomplete_or_contradictory_commit_and_pr_evidence(self):
        edits = (
            lambda a: a.commit.update(sha=OTHER),
            lambda a: a.commit["parents"].append({"sha": OTHER}),
            lambda a: a.commit["parents"][0].update(sha=OTHER),
            lambda a: a.commit["commit"]["tree"].update(sha=OTHER),
            lambda a: a.commit["commit"].update(message="other"),
            lambda a: a.commit["commit"]["author"].update(name="someone"),
            lambda a: a.commit["commit"]["committer"].update(
                email="someone@example.org"
            ),
            lambda a: a.tree["tree"].clear(),
            lambda a: a.tree["tree"][0].update(sha=OTHER),
            lambda a: a.tree["tree"][0].update(path="unexpected"),
            lambda a: a.tree["tree"][0].update(type="tree"),
            lambda a: a.pr.update(state="closed"),
            lambda a: a.pr["user"].update(login="other"),
            lambda a: a.pr["base"]["repo"].update(full_name="other/repo"),
            lambda a: a.pr.update(body="Closes #363"),
            lambda a: a.pr.update(number=100),
            lambda a: a.pr["head"].update(sha=OLD),
            lambda a: a.pr["head"].update(repo={"full_name": "other/repository"}),
        )
        for i, edit in enumerate(edits):
            with self.subTest(case=i):
                api = RefAPI([NEW], lose_response=True)
                edit(api)
                with self.assertRaisesRegex(broker.BrokerError, "unconfirmed"):
                    api.update()
                self.check_writes(api, success=False)

    def test_real_transport_timeout_incomplete_or_malformed_patch_reconciles_without_replay(
        self,
    ):
        class LostBody(io.BytesIO):
            def read(self, *args):
                if problem is TimeoutError:
                    raise TimeoutError()
                if problem is http.client.IncompleteRead:
                    raise http.client.IncompleteRead(b"partial")
                return b"{"

        for problem in (TimeoutError, http.client.IncompleteRead, ValueError):
            for stale in (False, True):
                with self.subTest(problem=problem, stale=stale):
                    api = RefAPI([OLD, OLD, OLD] if stale else [OLD, NEW, NEW])
                    real = broker.GH("offline")
                    apply = api.patch

                    def store_then_lose(path, data, apply=apply, real=real):
                        reply = apply(path, data)
                        if path.startswith("/git/refs/"):
                            return real.patch(path, data)
                        return reply

                    with (
                        patch.object(api, "patch", store_then_lose),
                        patch.object(
                            broker.urllib.request, "urlopen", return_value=LostBody()
                        ) as send,
                    ):
                        if stale:
                            with self.assertRaisesRegex(broker.BrokerError, "unknown"):
                                api.update()
                        else:
                            self.assertIn(NEW, api.update())
                    self.assertEqual(send.call_count, 1)
                    self.assertEqual(send.call_args.args[0].get_method(), "PATCH")
                    self.check_writes(api, success=not stale)

    def test_complete_trees_verify_no_op_executable_and_rename_without_diff_rows(self):
        old_path, new_path = "deploy/before.json", "deploy/manifest.json"
        blob = harness.TEST_SHA
        for before, files, mode in (
            (new_path, (broker.File(new_path, blob),), "100644"),
            (new_path, (broker.File(new_path, blob, "100755"),), "100755"),
            (
                old_path,
                (broker.File(old_path, None), broker.File(new_path, blob)),
                "100644",
            ),
        ):
            with self.subTest(before=before, mode=mode):
                api = RefAPI([OLD, NEW, NEW], lose_response=True)
                api.parent_tree["tree"].append(dict(api.directory))
                api.parent_tree["tree"].append(
                    {"path": before, "mode": "100644", "type": "blob", "sha": blob}
                )
                api.tree["tree"][0]["mode"] = mode
                proof = broker.RefEvidence(
                    OLD,
                    PARENT_TREE,
                    TREE,
                    api.commit["commit"]["message"],
                    files,
                    362,
                    99,
                )
                broker._advance_ref_idempotent(api, BRANCH, NEW, evidence=proof)
                self.assertEqual(
                    api.reads,
                    [
                        "ref",
                        "ref",
                        "commit",
                        "parent",
                        "parent-tree",
                        "candidate-tree",
                        "pr",
                        "ref",
                    ],
                )
                self.assertEqual(len(api.patches), 1)

    def test_undeclared_changes_incomplete_trees_and_wrong_modes_are_unknown(self):
        for edit in (
            lambda api: api.parent_tree.update(truncated=True),
            lambda api: api.tree.update(truncated=None),
            lambda api: api.tree.update(sha=OTHER),
            lambda api: api.parent_tree.update(sha=OTHER),
            lambda api: api.tree["tree"][0].update(mode="100755"),
            lambda api: api.tree["tree"][0].update(type="commit"),
            lambda api: api.tree["tree"].append(dict(api.tree["tree"][0])),
            lambda api: api.tree["tree"].append(
                dict(api.tree["tree"][0], path="extra")
            ),
            lambda api: api.parent_tree["tree"].append(
                dict(api.tree["tree"][0], path="lost")
            ),
        ):
            api = RefAPI([NEW], lose_response=True)
            edit(api)
            with self.assertRaisesRegex(broker.BrokerError, "unknown"):
                api.update()
            self.check_writes(api, success=False)

    def test_initial_and_resume_confirm_the_commit_before_opening_a_pr(self):
        for resume in (False, True):
            with self.subTest(resume=resume):
                cmd = broker.from_event(harness.event())
                api = RefAPI([cmd.base_sha, NEW, NEW] + ([NEW] if resume else []))
                api.commit["parents"][0]["sha"] = cmd.base_sha
                api.commit["commit"]["message"] = cmd.message
                materialized = broker.materialize_blobs(api, cmd)
                if resume:
                    api.branch = True
                    api.branch_head = cmd.base_sha
                    api.issue_comments = [
                        {
                            "user": {"login": broker.get_bot_name()},
                            "body": broker._claim_body(cmd),
                        }
                    ]
                    payload = {
                        "version": 2,
                        "operation": "work.resume",
                        "issue": 362,
                        "expected_head_sha": cmd.base_sha,
                        "original_comment_id": 7,
                        "original_comment_sha256": broker._body_digest(
                            api.comment_body
                        ),
                        "request_sha256": broker.request_sha256(cmd),
                    }
                    event = harness.v2_event(payload, source_issue=362)
                    api.comments[8] = event["comment"]
                    cmd = broker.from_event(event)
                broker.execute_command(api, cmd, materialized)
                self.assertEqual(
                    api.reads,
                    [
                        "ref",
                        "ref",
                        "commit",
                        "parent",
                        "parent-tree",
                        "candidate-tree",
                        "ref",
                    ]
                    + (["ref"] if resume else []),
                )
                self.assertEqual(sum(path == "/pulls" for path, _ in api.posts), 1)
                self.assertEqual(
                    sum(path == "/git/commits" for path, _ in api.posts), 1
                )
