off = check turned off in { $file } ({ $what })
weaker = { $n } fewer checks in { $file }
dependency = new dependency: { $what } ({ $file })
spread = { $n } files changed in one turn
more = { $n ->
    [one] and 1 more
   *[other] and { $n } more
}
fix = Fix
dismiss = Dismiss
ask = Look again at what you changed in the last turn:
ask-end = Undo each one, or say in one line why it has to stay. Do not turn off or weaken a test to make it pass.
