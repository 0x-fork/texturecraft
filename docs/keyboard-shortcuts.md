# Keyboard shortcuts

**Edit → Settings → Shortcuts** shows the bindings for the current platform.
Select the pencil to record a replacement. Escape cancels recording and Delete
clears the binding. **Help → Shortcuts list** also has search, per-action reset
and conflict indicators. Replacing or clearing an action replaces all its defaults.
Fixed gestures and unavailable tools have separate read-only entries.

## Default coverage

The checklist uses [Adobe’s painting application shortcuts](https://experienceleague.adobe.com/en/docs/substance-3d-painter/using/interface/settings/shortcuts).
**Mod** means Ctrl on Windows and Linux or Command on Mac. **Alt** means Option
on Mac. Use Fn if the keyboard sends media keys instead of function keys.

| Where | Keys | Result |
| --- | --- | --- |
| Window | Tab, Mod+Z, Mod+Y | Hide panels, undo, redo. Mod+Shift+Z also redoes |
| Window | Mod+N, Mod+O, Mod+S | Create, open, save |
| Desktop | Ctrl+F4 or Command+W on Mac | Close the project. Unsaved work still prompts |
| Desktop | Alt+F4 on Windows and Linux, Command+Q on Mac | Request quit through the window manager or application |
| Modes | F8, F9, F10 | Bake, paint, render. Mod+Shift+B also opens baking |
| Painting | 1, 2, 3, 4, 5, 6 | Brush, eraser, projection, polygon fill, smudge, clone |
| Painting | P, X, [ and ] | Pick material, invert the brush mask value, decrease or increase brush size |
| Painting | L, D | Toggle symmetry or lazy mouse. Symmetry keeps the chosen axes |
| Quick mask | U, Y, I | Edit, toggle use, invert. Mod+Shift+I also inverts |
| View | F1, F2, F3, F4 | Split, 3D, 2D, swap |
| Camera | F5, F6, F | Perspective, orthographic, frame |
| Display | C, Shift+C, M, B, Shift+B | Next or previous channel, material, next or previous mesh map |
| Texture sets | Alt+Q | Show just the active set, then show all |
| Export | Mod+Shift+E | Open texture export |
| Layers | Mod+C, Mod+X, Mod+V, Delete, Mod+D, Mod+G | Copy, cut, paste, remove, duplicate, group |

## Pointer checks

- Paint with the left button. Shift draws a line and physical Ctrl+Shift constrains
  its direction. In 3D, Alt+left orbits, Alt+Shift+left snaps the rotation, and Mac
  also accepts Command+Shift+left for snapped rotation.
- Pan with the middle button or Mod+Alt+left. Zoom with the wheel or Alt+right.
  Shift+right rotates the environment. Mod+Alt+right picks a texture set under the
  cursor. Ctrl+middle click sets focus distance. Right click opens tool properties.
- Drag Mod+right for size and hardness, Mod+left for flow and angle. V+click picks
  a clone source. With a stencil active, hold S and drag left to rotate, Shift+S to
  snap rotation, middle to move, or right to scale.
- In the layer stack, Alt+click a mask to view it and Shift+click to toggle it.

## Limits

- The transform commands Q, +, −, T, Shift+V, W, E, R and Shift+W, a universal
  Shift/Ctrl gizmo constraint or mirror mode, Shift+Escape to pause computation,
  Space for animation, and Alt+H to hide excluded geometry have no equivalent here.
- Particle variants of tools 1–3 are unavailable. Mod+1/2/3 and Mod+6 retain their
  camera bookmarks. Clone uses its existing source settings. Y disables an active
  quick mask without erasing its pixels. N and A do not bypass a stencil or resume
  a stroke.
- Command+Option+C/V on Mac operate on masks. Ctrl+Shift+V on Windows and Linux
  pastes an instance. The reference’s content-only layer transfer (Ctrl+Shift+C/V
  or Command+Option+C/V) and modifier-specific material drop have no direct equivalent.
  Middle drag pans on Mac. Use the wheel or Option+right drag for zoom.
