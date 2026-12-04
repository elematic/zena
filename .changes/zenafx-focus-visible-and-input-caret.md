## zenafx

### Added

- Keyboard focus visibility flag (`focusVisible` in `zenafx-ui`, `HostAttribute::FocusVisible`, `WatchFlags::FOCUS_VISIBLE`, and `CoreEvent::FocusVisible`) tracking pointer versus keyboard modality across `zenafx-render`, `zenafx`, `zenafx-web`, `zenafx-platform`, and `zenafx-ui`, with `focusRingStyle` and control focus rings switching from `When(focused)` to `When(focusVisible)`.

### Fixed

- Suppressed outer focus outline rings on pointer clicks while preserving keyboard navigation rings across `Button`, `ToggleButton`, `SegmentedControl`, `Tabs`, `Select`, `Combobox`, `Radio`, `Slider`, `Checkbox`, `Switch`, `Callout`, `MenuButton`, `Toast`, `SplitView`, `CodeEditor`, and `TextInput` clear buttons, and preserved `focus-visible` on `focused` forced states.
- Stopped `Tabs` close-button `onPointerDown` propagation (`Answer.StopPropagation` on primary press) so closing an inactive tab does not activate it or bounce tab focus.
- Fixed missing text carets in focused empty `TextInput` fields by expanding the visibility cull rect of editable nodes in `RenderCore::emit_layer_commands` so zero-width empty `Text` runs inside `Overflow::Hidden` containers still emit their caret quad.
- Switched `TextInput` and `TextArea` focus styling to border focus color without an outer outline ring.
- Raised Dark `Select` hover fill (`itemBgHover`) from `neutralScale.s800` to `neutralScale.s700` to distinguish hovered items from the `neutralScale.s800` overlay surface, and added a `When(hovered)` rule to `selectRowSelectedStyle` (`itemBgActive` / `itemTextSelected`) so hovering a selected option preserves selection contrast.
