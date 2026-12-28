# egui-toast

Toast notifications for [egui](https://github.com/emilk/egui) 0.38: a queue of
`info` / `success` / `warning` / `error` toasts with optional detail text,
action buttons, a close cross, auto-expire (paused while the pointer is over a
toast), an anchor corner, a visible-count limit and a theme.

## Quick start

```rust
use egui_toast::{Toast, ToastActionEvent, Toasts};

// `ctx: &egui::Context`. Keep `toasts` in the app state.
let mut toasts = Toasts::new();
const OPEN_HEAPS: u64 = 1;
toasts.push(
    Toast::warning("Память почти исчерпана")
        .detail("Занято 92 % лимита")
        .action(OPEN_HEAPS, "Открыть в «Кучах»"),
);

// Every frame, after the rest of the UI.
let events = toasts.show(ctx);
if let Some(ToastActionEvent { id: OPEN_HEAPS, .. }) = events.action {
    // open the heaps view
}
```

## Features

- **Kinds**: `Toast::info/success/warning/error(text)`, `.detail(..)`,
  `.action(id, label)` (any number), `.close_button(bool)`, `.keep_on_action(bool)`.
- **Lifetime**: default 5 s (`Toasts::default_duration`), `.duration(secs)`,
  `.sticky()`. A timer starts when the toast becomes **visible** (toasts
  beyond `Toasts::max_visible` wait in the queue).
- **Accent**: `.accent(color)` replaces the stripe color of the kind;
  `t.set_accent(None)` in `update` brings it back.
- **Pause**: while the pointer is over **any** toast, or keyboard focus is on
  an action button or the close cross, the deadlines of the whole
  stack stand still and no timer is armed; on leaving, the remaining time
  resumes. Deadlines also stand while the window is unfocused
  (`InputState::focused`), and a frame that arrives more than 1 s after the
  scheduled wake-up (minimized window, stalled process) is treated as a pause,
  so toasts do not expire unseen.
- **Events** `ToastEvents { action: Option<ToastActionEvent { toast, id, payload }>, dismissed:
  Vec<(ToastId, ToastDismissReason)> }`. `ToastDismissReason`: `Expired`,
  `CloseButton`, `Action`, `Programmatic`. Every event is reported **once**,
  by the `show` call (pass) in which it happened; in an egui multi-pass frame
  the second call returns only new events, so handle events in every call.
- **Update in place**: `Toasts::update(id, |t| ..)` (or `update_in(ctx, ..)`)
  edits text, kind, detail and actions of a shown toast without moving it or
  replaying the entrance. The timer is explicit: `t.restart_timer()`,
  `t.extend_timer(secs)`, `t.set_duration(secs)`, `t.set_sticky()`; the next
  `show` re-arms the single `request_repaint_after`, so an extended toast
  still expires on time with no input.
- **Grouping (opt-in)**: `Toast::group_key(key)` — a repeat with the same key
  merges into the queued toast (latest content, same slot, timer restarted)
  and a `×N` counter appears inside the card (`ToastLabels::repeat`, template
  `"×{n}"`). `Toasts::push_outcome(toast) -> ToastPush { id, merged, count }`
  tells whether it merged. Without a key every `push` is a new toast.
- **Listing for tests**: `Toasts::queued() -> impl Iterator<Item =
  ToastInfo>` (`id`, `kind`, `text`, `detail`, `actions`, `remaining`,
  `count`, `shown`) lists the **whole** queue (shown and waiting, closing ones
  excluded) without a `Context` — a pure read, no painting, no repaint
  requests; filter by `shown` for what was drawn. It first drains the
  `ToastSender` channel through the same intake as `show`, so
  toasts sent from other threads are visible before any frame.
  `shown == false` marks waiting toasts; their `remaining` is `None` (the timer
  starts when a toast becomes visible), and for shown ones it is as of the last
  frame.
- **Action payloads**: `Toast::action_with(id, label, payload)` attaches any
  `Any + Send + Sync` value (`ToastPayload`, `Arc`-backed, `downcast_ref::<T>()`
  / `downcast::<T>()`) that comes back in `ToastActionEvent::payload` — also for
  toasts sent via `ToastSender` from worker threads. Payloads compare by
  identity (`Arc::ptr_eq`).
- **Placement**: `Toasts::anchor(Align2)` (default right-bottom), `.margin`,
  `.width`, `.max_visible`. One `Area` per card at `Order::Tooltip`, positioned
  from cached card heights; the gaps between cards are empty, so clicks and
  scroll there reach the widgets underneath. The layer is above modals:
  toasts stay clickable while a modal is open.
- **Theme** `ToastTheme` (`Toasts::theme(&t)`): card, stroke, shadow, fonts,
  kind stripe colors, action button, close cross. Default —
  `ToastTheme::from_visuals`; from a palette —
  `egui_theme_kit::widgets::toast_theme` (feature `toast`). Action-button ink
  is chosen for WCAG contrast.
- **Accessibility**: each toast is an AccessKit `Alert` (warning/error,
  assertive live region) or `Status` (polite) node labelled "kind: text.
  detail" with an id stable per toast; the close cross is a button labelled by
  `ToastLabels` (`ru()` by default, `en()`).
- **Repaints**: none when the queue is empty or every visible toast is sticky
  or the stack is paused (pointer or keyboard focus); otherwise one `request_repaint_after` for
  the nearest deadline. A new card is measured and laid out within the same
  frame (`request_discard`, or one more frame if egui allows no more passes);
  a card closed by click requests one more frame. `Toasts::push` does not wake
  the UI; use `push_in(ctx, toast)` from outside a frame (UI thread) or
  `Toasts::sender(ctx)` from any thread.
- **From other threads**: `Toasts::sender(&ctx) -> ToastSender` (`Clone +
  Send`); `send(toast) -> ToastId` queues the toast and calls
  `request_repaint`; `show` drains the channel at the start of a frame.

## API

- `Toasts::new`, `.id_salt`, `.anchor`, `.margin`, `.width`, `.max_visible`,
  `.default_duration`, `.theme`, `.labels`, `.push`, `.push_in`, `.sender`,
  `.push_outcome`, `.update`, `.update_in`, `.queued()`,
  `.dismiss`, `.clear`, `.len`, `.is_empty`, `.show(ctx) -> ToastEvents`; for
  tests `.close_button_id(ToastId)`,
  `.card_rect(ctx, ToastId)`, `.close_button_rect(ctx, ToastId)`.
- `ToastEdit` (`.text`, `.kind`, `.count`, `.set_text`, `.set_kind`,
  `.set_detail`, `.clear_detail`, `.add_action`, `.add_action_with`,
  `.clear_actions`, timer methods), `ToastInfo`, `ToastPush`,
  `ToastActionEvent`, `ToastPayload` (`::new(value)`).
- `Toast` (`::new(kind, text)`, `.kind()`, `.text()`, `.close_button(bool)`,
  `.group_key(key)`),
  `ToastKind`, `ToastId`, `ToastDuration`, `ToastAction`, `ToastSender`,
  `ToastDismissReason`, `ToastEvents`, `ToastLabels`, `ToastTheme`
  (`.kind_color(kind)`, `.action_ink()`), `CLOSE_RED`.
