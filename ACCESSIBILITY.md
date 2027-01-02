# Accessibility in RiftClips

Report a barrier through [a bug report](../../issues/new?template=bug.md). Include the task, Windows display scale and input method if relevant. A text description is enough. You do not need to disclose a disability or attach personal recordings.

## Keyboard navigation

In the main window, use Ctrl+Home for Dashboard, Ctrl+1 for Clips, Ctrl+2 for Full matches, Ctrl+3 for Capture events and Ctrl+4 for Settings. Tab and Shift+Tab move between controls. Focus the Performance graph and use Left and Right to inspect its values. In Ranked progress, use the date picker to inspect recorded days without hovering. Ctrl+F on Dashboard opens Clips with search focused.

Use Ctrl+F in either library to focus search. Escape in the search box clears the current filters. In Capture events and Settings, Ctrl+S saves all pending settings. Changing capture settings during recording splits the recording. Saving just the accent colour or contrast leaves capture running.

In Settings, open Accessibility to preview accent colours and high contrast controls and review shortcuts. Save settings to keep these preferences. Page transitions follow Windows animation settings and are disabled in high contrast mode. Windows screen-reader support remains limited.

## Reviewing a Windows UI change

- Complete the task with Tab, Shift+Tab, Enter, Space and Escape. Check focus order, visible focus, dialog dismissal and focus return. Provide a keyboard alternative for right-click actions.
- Try the smallest supported window at 100%, 150% and 200% scaling. Check long device names and paths. Make sure actions remain reachable and text stays legible.
- Check dark and high contrast settings. Pair status colours with words or shapes. Aim for 4.5 to 1 text contrast and 3 to 1 for large text and control boundaries.
- Test with Narrator. Check control names, state changes and error recovery. Document unsupported interactions in the PR.
- Disable animation effects in Windows and check that transitions can be skipped. Avoid flashing and time-limited instructions.
- Include text alternatives for images in documentation and captions or a transcript for instructional videos.

Record the checks you actually ran and any barriers still present. These are review goals, not a claim of conformance.
