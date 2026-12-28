# 046. Preserve the first decision

The [queue](../../backend/src/workstore.rs) captures shadow membership and available profile and model revisions at intake. Recomputing history with the latest settings would distort comparisons. Keep unconfirmed cases separate and compare only confirmed suggestions. Leases and bounded retries recover processing failures. Retrying classification must never authorize dispatch. Revisit retention before collecting live data.
