# Accessibility in RiftClips

Report a barrier through [a bug report](../../issues/new?template=bug.md). Include the task, Windows display scale and input method if relevant. A text description is enough. You do not need to disclose a disability or attach personal recordings.

## Reviewing a Windows UI change

- Complete the task with Tab, Shift+Tab, Enter, Space and Escape. Check focus order, visible focus, dialog dismissal and focus return. Provide a keyboard alternative for right-click actions.
- Try the smallest supported window at 100%, 150% and 200% scaling. Check long device names and paths. Make sure actions remain reachable and text stays legible.
- Check dark and high contrast settings. Pair status colours with words or shapes. Aim for 4.5 to 1 text contrast and 3 to 1 for large text and control boundaries.
- Test with Narrator. Check control names, state changes and error recovery. Document unsupported interactions in the PR.
- Disable animation effects in Windows and check that transitions can be skipped. Avoid flashing and time-limited instructions.
- Include text alternatives for images in documentation and captions or a transcript for instructional videos.

Record the checks you actually ran and any barriers still present. These are review goals, not a claim of conformance.
