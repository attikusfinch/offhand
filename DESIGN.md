# Offhand design

A white floating panel, 296 logical pixels wide, that grows only when a drawer is open. Direct2D and DirectWrite, Segoe UI and Segoe Fluent Icons.

**Identity.** The user's pointer is an ordinary arrow. Agents get its mirror image: the pointer of the other hand. The icon shows both, a large white arrow and a small apricot one that fits into its notch, on cobalt.

**Color.** White surface, near-black ink, cobalt `#2952E3` for actions and the first agent. Fuchsia, ochre and other hues mark further agents. Amber means paused, red means an error. Color never carries meaning alone.

**Panel.** Header with pause, history, hide and close. One 48 px row per process: icon, title, last action and a miniature of the window with live agent pointers. Then a bar with Add, Session and Demo. History and the window picker open in the same drawer below.

**Markers.** A pointer, a ring at the exact place and a label with the agent and the verb. They ignore the mouse, hide when another window covers the point and fade after 3.5 seconds.

**Motion.** 160 to 260 ms, ease-out, only for movement of a pointer and for opening a drawer. With animations turned off in Windows everything changes at once.

**Language.** Russian or English, following Windows. `OFFHAND_LANG=ru|en` overrides it.
