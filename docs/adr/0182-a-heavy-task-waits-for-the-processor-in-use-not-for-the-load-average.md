# 0182. A heavy task waits for the processor in use, not for the load average

Status: accepted (2026-12-25). Amends 0114 (its limit of load, cores × 1.5).

## Context

The head of the heavy queue waits while the one-minute load average is over cores × 1.5. Measured on the ten-core Mac on the night of 2026-12-25: load 31 to 49 while 23 % to 48 % of the processor was idle. The average counts who waits for the disk, and it remembers a minute. A check waited 5 minutes behind a task that waited for nothing.

## Decision

- The load holds a task only while 85 % or more of the processor is in use, over a window of at least 5 seconds. With less, the load is read as the cores in use.
- Until there are two readings, the load average decides alone, as before.
- The free memory (2 GB), the slots of each machine and the split of the cores between tasks stay as they are.

## Options

- A higher limit of load: it moves the same mistake to another number.
- No limit but the slots: two builds beside somebody's own work would then take the whole machine.

## Consequences

The page of the machines shows the processor in use, not a load turned into a percentage. A burst shorter than 5 seconds is not seen.
