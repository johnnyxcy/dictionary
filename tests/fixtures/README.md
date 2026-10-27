# CLI contract fixtures

`exec-0.162.1-success.jsonl` was captured on 2026-10-12 from the installed Codex CLI 0.162.1, using `gpt-6-astra` at `low` effort and the user's local `dict` skill to look up “serendipity”. Only the opaque thread ID was replaced with `fixture-thread`.

The observed stream delivers one completed agent message, then terminal usage. Cached input is already included in input tokens. The additional `cache_write_input_tokens` field demonstrates that the parser tolerates counters it does not yet consume. Reasoning output was reported as zero in this capture; fixtures and validation also cover nonzero subset counts and absent fields.

Process tests replay this capture through a local fake executable. Normal tests perform no model calls and do not depend on a logged-in Codex account.

`activity-cli.py` is a **synthetic** manual UI fixture. It implements just enough metadata discovery and delayed JSONL events to check thinking, work messages, partial answers, completion, and automatic activity collapse. The generated entry is explicitly marked as a fixture. Its companion `activity-skill.md` is also test-only. The supported event families are described in the [official non-interactive documentation](https://learn.chatgpt.com/docs/non-interactive-mode#make-output-machine-readable).

After `cargo build --locked`, launch an isolated profile:

```sh
python3 scripts/bundle-dev.py --name 'JDict Stream Test' \
  --data-dir /tmp/dictionary-stream-test \
  --cli "$PWD/tests/fixtures/activity-cli.py"
open 'target/JDict Stream Test.app'
```

Submit `break the ice` for success, or `simulate failure` for a failure after partial output. Each run takes approximately 14 seconds. No credentials or external service are used. Never use these synthetic counters as real usage data.

## Concurrent requests

`concurrent-cli.py` supplies per-input partial answers, activity, and token counters. Each process waits for a release file, allowing tests to control completion order without timing guesses. Automated service tests exercise three simultaneous processes, queue advancement, active-key deduplication, cached navigation at capacity, regeneration, targeted cancellation, failure isolation, and shutdown cleanup. View-state tests separately cover delayed navigation and background updates.

```sh
python3 scripts/bundle-dev.py --name 'JDict Concurrency Review' \
  --data-dir /tmp/dictionary-concurrency-ui-qa \
  --cli "$PWD/tests/fixtures/concurrent-cli.py"
open 'target/JDict Concurrency Review.app'
```

Submit several distinct inputs. The first three run; subsequent entries show Queued. To finish one, create its gate file:

```sh
python3 - <<'PY'
from hashlib import sha256
from pathlib import Path
text = 'alpha'  # Exact submitted text, including whitespace.
control = Path('/tmp/dictionary-concurrency-ui-qa/runtime/fixture-control')
control.mkdir(parents=True, exist_ok=True)
(control / ('release-' + sha256(text.encode()).hexdigest())).touch()
PY
```

Use Stop to cancel the selected request. An input of `simulate failure` fails when released. Gates remain on disk, so reuse a fresh data directory for another controlled run. The fixture exits after two minutes if never released. `started-*.json` files record process IDs and original inputs; queued cancellations never produce them. This fixture never calls a model.

The special input `crash after usage fixture` reports a completed answer and usage immediately, then waits for its release file before exiting. Recovery tests use that boundary to kill the service after usage is checkpointed but before the process finishes. A second case kills it during a partial answer with unknown usage. Both restart the service against the same isolated database and verify that opening the recovered entry submits no new inference. Cleanup targets only process groups recorded by the test fixture.

## macOS job notifications

Package `concurrent-cli.py` with a distinct app identity and data directory so permission prompts and history remain separate from the normal application:

```sh
python3 scripts/bundle.py --name 'JDict Notification Review' \
  --data-dir /tmp/jdict-notification-review \
  --cli "$PWD/tests/fixtures/concurrent-cli.py"
open 'target/JDict Notification Review.app'
```

Submit a new input and allow the macOS notification prompt. Release it using the gate file described above, under `/tmp/jdict-notification-review/runtime/fixture-control`. Verify a completion banner, then click it while JDict is hidden to open that exact result. Repeat with `simulate failure` for a failure banner and with Stop for no banner. Opening a cached entry or history must not create another notification. A fresh isolated app identity can test denial and a completion before permission is answered; enabling notifications later in System Settings should take effect on the next new job. Automated notification policy tests exercise concurrent completion ordering, permission races, deduplication, cancellation, save errors, and bounded Unicode previews without interacting with Notification Center.
