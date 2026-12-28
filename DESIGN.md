# Offhand design

A white matte floating panel, 308 logical pixels wide, that grows only when a drawer is open. Direct2D and DirectWrite, Segoe UI. The icons are drawn by the program: lines of one width with round ends.

**Identity.** The user's pointer is an ordinary black arrow. Every agent is a character: a chubby pointer of the other hand, with eyes. It looks the same over the app, on the app icon in the list and in the history. The program icon is the same character in white on pink.

**Color.** The interface itself is black, white and gray: ink `#16171A`, wash `#F4F4F6`. Color belongs to agents, so anything colorful is an agent. The exceptions are the pink `#F04C6C` of the logo, amber for a pause and red for an error. Color never carries meaning alone.

**Shape.** Radius 22 for the panel, 15 for rows, full capsules for buttons. Switches for things that apply at once. One black button at most per screen.

**Panel.** The first screen explains whose pointer is whose and has one button. After that, one 64 px row per app: icon, title, last action and a miniature of the window with live pointers. Then a line about the separate desktop, which opens a plain explanation. Below are two capsules, Add a window and Pause. History and the window picker open in the same drawer.

**Markers.** The character touches the exact place with its nose, a ring marks the action and a capsule names the agent and the verb. They ignore the mouse, hide when another window covers the point and fade after 3.5 seconds.

**Motion.** 160 to 260 ms, ease-out, only for movement of a pointer and for opening a drawer. With animations turned off in Windows everything changes at once.

**Language.** Russian or English, following Windows. `OFFHAND_LANG=ru|en` overrides it. Words are for people: a window, a pause, a desktop, never a session or a token.
