# Design System: Revin Switchyard

## 1. Visual theme & atmosphere
An engineering workspace organized around handing work to an agent. Everyday
density (6/10), asymmetric layout (7/10), restrained motion (4/10). The task
editor is the foreground. A branching line connects the identity to the team.

## 2. Color palette & roles
Ember: graphite canvas #191A1D, rail #131417, paper #232529, ink #F4F4F5,
apricot #F4A261 for focus and action. Desktop uses eucalyptus #78CCB4 on
#171B1D, or #176D5B on #F6F8F8. One accent per theme. Reserve semantic
colors for errors, approvals and live status. Respect user palette overrides.

## 3. Typography
Geist 600 for headings (22-30 px) and selection (14 px), Geist 400 for body
(14-15 px), Geist Mono for code and shortcuts. Aim for 65 characters per
prose line. Preserve user fonts, text scaling and multilingual fallback.

## 4. Components
Use one outlined writing surface with an attached tool strip. Keep work
lists flat with hairline separators. Tint active navigation, underline the
current workspace, and keep keyboard focus visible. Labels above fields,
inline errors below. Empty lists should offer a next action, not fake rows.

The model browser pairs a fixed source label with a rail of provider marks.
Use Geist for family names and Geist Mono for comparable token prices. The
active model has a check; a hover only previews settings. Below 768 px the
tuning controls replace the list and provide a back action. Agent handoffs
show the destination and editable context before any prompt is sent.

## 5. Layout

### Shared interaction contract

- Build provider lists, new action menus and workspace selectors with
  `action_rows::row` (flow) or `action_rows::paint` (fixed slot). One hit
  target across the full width. Never stack individually framed buttons.
- Use `motion::menu` for one-shot commands and `menu_stay_open` only when
  toggles or filtering should preserve the menu. A compact command is 44 px
  high; a title with a single explanatory line is 56 px. Keep a 2 px row gap.
- Align marks at x=24 and text at x=46. Use official artwork via `paint_brand`
  or `paint_agent` for providers, Tonal via `art::icon_resp` for actions. Reserve the trailing
  slot for a check, disclosure chevron or shortcut. Selection is not hover.
- Group related choices on one surface, 12 px corners, one subtle outline,
  inset separators. Use theme tokens, not hard-coded light/dark RGB values.
  Keep focus visible and provide an accessible name for every row.
- Dialogs: lead with the task, then the account or billing implication.
  Keep labels above fields. Put secondary actions by their section, Cancel
  and a single accent confirmation at the right of the footer. Keep the
  primary action reachable on short windows; scroll the choices instead.
- Before delivery inspect headless renders with the popup actually open,
  long labels, a narrow viewport and both light and dark palettes. Exercise
  success, cancel and error states; a render alone cannot prove routing.

```
navigation | task and running sessions | people and shortcuts
history    | recent work and usage     |
account    |                           |
```
Use the right column only with room for the editor. Otherwise put its
actions below the prompt. Collapse the navigation to icons on small windows.
Keep the writing column bounded and align headings to its left edge.

## 6. Motion
Ease the routing lines into place once. Stagger visible rows briefly, animate
selection and focus in place, and pulse only for actual work. Respect reduced
motion. Avoid continuous redraws on idle screens.
Animate the action inside each Tonal glyph, not the button's layout. Start
on focus or pointer entry, acknowledge activation, and settle to the supplied
SVG. Only running tools repeat. Keep brand marks and language logos intact.

## 7. Anti-patterns
No emoji decoration, Inter defaults, serif UI, pure black, neon glow, gradient
headlines, custom cursors, overlapping controls, equal three-card feature
rows, generic names, invented metrics, promotional filler or remote art dependencies.
