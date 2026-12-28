# 047. Gate simulator writes

Separate evaluation from writes. Require installation and project permission, and leave writes off initially. Applying updates directly inside a webhook could lose the receipt after a partial failure. Stop controls prevent future work and cannot undo completed changes. Revisit reconciliation, visibility and locking before adding replicas or a remote dispatch adapter.
