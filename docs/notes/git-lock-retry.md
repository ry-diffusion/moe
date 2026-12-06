# Git lock collisions: retry and defer (card #248)

- `git worktree add/remove` (orchestra/worktree.rs `git_worktree`) take a per-project in-process
  mutex, held only around the git call (never across gates), and retry up to 3 attempts with
  200 ms backoff when stderr mentions `.lock` (`should_retry`).
- An ADR commit (`adr` tool) is deferred while `Moe.integrating` is `Some`: it waits in
  `Moe.adr_deferred` and `integrated()` flushes it on success AND failure. A lock error on the
  commit is retried once after 2 s (`commit_adr_retrying`).
- Manual check: from a project, start several workers at once (spawn 4+ cards in a burst) and
  confirm moe.log has no "Unable to create ... index.lock" and every card has a worktree; call the
  `adr` tool during an integrate and confirm the commit lands right after it ends.
