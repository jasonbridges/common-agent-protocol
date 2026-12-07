# Friday scheduling and email delivery

## Default weekly cadence

Use the owner's explicitly selected cadence, local timezone and delivery window. A weekly Friday report is one possible configuration; do not establish a recurring task without authorization. The report window covers the seven days before generation (or the previous report interval), with an explicit period in the report. Compare against prior week's normalized snapshot when available.

## Independent delivery states

1. `report_generated`: local report artifacts produced and visually inspected.
2. `chat_delivered`: report linked in the scheduled ChatGPT result.
3. `email_connected`: verified Gmail connection for the reporting task.
4. `recipient_confirmed`: verified destination address belonging to intended recipient (never infer from GitHub profile or username).
5. `email_sent`: provider returns a successful message/send identifier for the intended recipient and attachment or supported link.

Do not claim `email_sent` based on `report_generated`, an email draft, or the task having run. The weekly task should still produce a report when email is unavailable and plainly state what remains to enable email delivery.

## Subject and message

**Subject:** `[repository-name] Weekly Engineering Portfolio — YYYY-MM-DD`

Brief body: one-sentence assessment, top three highlights (with PR/issue sources), two largest blockers, requested decision/action, source as-of timestamp, and link/attached PDF. Do not dump the full report into the email body. Use Gmail to send only when connection/permission and recipient are confirmed; link-only if the connector lacks attachment support and the user has authorized that destination. The user controls enabling Gmail and any required consent.

No SMTP passwords, API keys, direct webhook tokens, recipient guesses, or service-account impersonation. Do not use undocumented Gmail endpoints or a non-email notification as proof that mail was delivered.
