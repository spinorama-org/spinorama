# Native UI component audit

Spinorama builds against `gpui-ui-kit` 0.11.2 at `7cf1a4da`. The catalogue, measurement workspace and Saved screens share a shell. The desktop menu shares the page toolbar. Phones keep the primary destinations in the footer. The catalogue toolbar puts the menu, search field, filters, sort and command shortcut on one line.

## Patterns now shared

| Pattern | Toolkit component | Application behavior |
| --- | --- | --- |
| Window layout | `AppShell` | The phone footer occupies its own space inside the device safe area. Expanded charts can use that space. |
| App menu | `Popover`, `ButtonSet` | The catalogue menu groups product type and layout. Escape, Android Back and outside clicks dismiss it. |
| Location | `Breadcrumbs`, `Select` | Page trails support direct clicks and keyboard navigation. Speaker, Compare and Similar use a Home icon followed by the selectors for the current page. The speaker path wraps its measurement controls and section buttons on phones. |
| Exclusive choices | `ButtonSet`, `Select` | Catalogue type, grid/list mode, product sections and Saved categories use app-owned selection. The four speaker sections stay directly selectable at phone widths. |
| Measurement workspace | `Select`, `ButtonSet`, `MetadataList` | A speaker’s model and origin determine the available measurement versions. Graph & EQ pairs each published frequency graph with the same graph after EQ. Details remain accessible from Summary. |
| Compare measurements | `Input`, `Select` | A virtualized speaker list displays the matched names. The pinned toolkit combobox omits the visible option label. Both rows stay editable above the chart. Each version selector lists measurements from its own selected origin. |
| Feedback | `EmptyState`, `Alert`, `Progress` | Search results explain how to recover from an empty search. Speaker loading errors retain their diagnostic message. Photo downloads report completed work against the number of requested photos. |
| Preferences | `SettingsForm`, `SettingsRow` | Wide regional settings align units and language with their controls. Small windows stack the label above each selector. |

## Remaining candidates

| Surface | Candidate | Interaction to preserve during migration |
| --- | --- | --- |
| EQ filter table | `Table` for the expanded four-column view | Retain filter order, signed gain, Q precision, and the spoken description of each filter. Keep the compact two-line view usable at phone widths. [Current table](src/app/equalizer.rs) |
| Reset app settings | `ConfirmDialog` for the inline confirmation | Restore focus on cancel. Keep the confirmation available if persistence fails and preserve the existing reset scope. [Current confirmation](src/app/settings.rs) |

The catalogue uses `uniform_list` with a visible-range callback to bound photo loading. A replacement list needs equivalent virtualization and visibility reporting. Interactive plots also need their existing coordinate mapping for inspection, zoom and curve selection. Toolkit controls can surround both surfaces while the application owns those behaviors.
