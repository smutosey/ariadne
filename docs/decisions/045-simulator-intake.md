# 045. Share the intake queue

A webhook can be lost and polling alone adds latency. The [simulator](../../examples/jira/mock.py) persists edits before sending events. Webhooks and polling converge on one queue keyed by project and issue. A repeated event preserves the first decision. A ticket closed before a poll may still be missed. Revisit event history and identity before accepting other sources.
