## workflow

### Added

- Durable suspend/resume support via `TaskStep.durable`, `TaskResult` (`Completed`, `Suspended`, `TaskFailed`), `StepStatus.Suspended`, `WorkflowResult.Suspended`, and `Engine.resume`.
- Entry condition gates (`when`) on `TaskStep`, `GateStep`, and `SubWorkflowStep` returning `ConditionResult` (`Enter`, `Skip`, `Hold`), plus `StepStatus.Skipped`.
- `workflow:snapshot` module (`snapshotToJson`, `snapshotFromJson`, `engineSnapshot`, `engineFromSnapshot`) and `Engine.loadState` for pure JSON state serialization and restoration without host I/O.
