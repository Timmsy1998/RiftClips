# Library view extensions

Add a UTF-8 file such as review.json under `%LOCALAPPDATA%\RiftClips-Rust\Extensions` and restart RiftClips. Create the directory if needed. Debug builds use RiftClips-Rust-Dev.

```json
{"version":1,"name":"Review favourites","query":"#review","favourites":true}
```

Select **Views** in Clips or Matches. The view fills in the current search and favourites controls and clears the clip event filter. Edit the search normally to refine it. Remove the file and restart to uninstall.

Each file defines one view. Use a unique name of up to 40 UTF-8 bytes containing letters, digits, spaces, underscores or hyphens. The query uses library search syntax and permits up to 160 bytes. Only favourites-only views may have an empty query. The favourites flag defaults to false.

The loader reads up to 64 directory entries and 4096 bytes per file. Keep the directory dedicated to extensions. Reparse points, unknown fields and unsupported versions are rejected. Views have no scripting, network, or command hooks.
