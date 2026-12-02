# Detect holder exit from the agent process and bound output drain

Status: accepted
Date: 2026-12-02
Card: #163

## Context

ADR 0003 requires a detached holder to replay agent output and reliably report the end. A child left behind can retain the agent's stdout and prevent EOF after the agent process has died.

## Decision

Detect exit by observing the child process, stop its remaining process group promptly, and bound the wait for buffered stdout before sending the exit notice. Keep the existing replay and detached-exit grace behavior.

## Options considered

Waiting for EOF can hide exit indefinitely. Sending exit immediately without draining can lose the last ACP frames.

## Consequences

Final buffered frames normally arrive before the exit frame. A pipe held open outside the agent group can no longer keep that holder alive indefinitely. The holder wire format stays compatible.
