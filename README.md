# UnitySpout2

Spout2 sender plugin for Unity. It shares Unity textures with other applications
(OBS via the Spout2 plugin, TouchDesigner, Resolume, etc.) through GPU shared
memory on Windows.

- Windows only, Direct3D 11 and Direct3D 12 (D3D12 goes through D3D11On12)
- GPU texture sharing without CPU readback or video encoding
- Sender and receiver
- No dependency other than system DLLs; the native plugin statically links its
  C runtime

## Installation

Add the git URL to `Packages/manifest.json`:

```json
{
  "dependencies": {
    "ng.imnya.unityspout2": "https://git.mizuki.guru/imnyang/UnitySpout2.git"
  }
}
```

## Usage

### Components

Add **Spout > Spout Sender** or **Spout > Spout Receiver** to any `GameObject`
(Add Component menu).

- `SpoutSenderComponent` sends a `Camera` (a render texture is created and
  assigned if the camera has none) or any `Texture`. Set the sender name in the
  inspector.
- `SpoutReceiverComponent` receives a sender by name, or the active sender if
  the name is empty. The frame is available as `ReceivedTexture`, and can be
  shown on a `Renderer` (material property) or copied into a `RenderTexture`.

### Scripting

`SpoutSender` and `SpoutReceiver` are plain C# classes; they don't need a
`GameObject`.

```csharp
using System.Collections;
using UnitySpout2;
using UnityEngine;

public class SenderExample : MonoBehaviour
{
    SpoutSender _sender;
    public RenderTexture target;
    public string senderName = "My Sender";

    void OnEnable()
    {
        // The name is what appears in the Spout source list of receiver apps.
        _sender = new SpoutSender(senderName, target);
        StartCoroutine(Capture());
    }

    void OnDisable()
    {
        StopAllCoroutines();
        _sender?.Dispose();
        _sender = null;
    }

    IEnumerator Capture()
    {
        // Push the frame after all cameras finished rendering into the texture.
        var eof = new WaitForEndOfFrame();
        while (true) { yield return eof; _sender?.Update(target); }
    }
}
```

```csharp
using UnitySpout2;
using UnityEngine;

public class ReceiverExample : MonoBehaviour
{
    SpoutReceiver _receiver;
    public Renderer target;

    void OnEnable()
      => _receiver = new SpoutReceiver("My Sender"); // null or "" = active sender

    void OnDisable()
    {
        _receiver?.Dispose();
        _receiver = null;
    }

    void Update()
    {
        _receiver.Update(); // call once per frame
        // The texture is reallocated when the sender changes size or format.
        if (_receiver.Texture != null) target.material.mainTexture = _receiver.Texture;
    }
}
```

`SpoutReceiver.GetSenderNames()` lists the senders that are running.

Notes:

- Sender textures should be `ARGB32` / `R8G8B8A8` (`R8G8B8A8_UNORM`).
- A receiver allocates `Texture` to match the sender (`R8G8B8A8`, `B8G8R8A8`,
  16/32-bit float, `R10G10B10A2` and `R16G16B16A16` are supported).
- Sender names are ANSI strings, as in other Spout applications.
- On unsupported platforms or graphics APIs the sender or receiver remains
  unavailable (`IsAvailable == false`) and logs the unsupported environment.
- `Dispose()` must be called explicitly; the finalizer only warns on leaks.

## Building the native plugin

The prebuilt DLL is included (`Runtime/Plugins/x86_64/UnitySpout2.dll`). The
plugin is written in Rust (`Plugin~/`, ignored by Unity). To rebuild it you need
a Rust toolchain with the `x86_64-pc-windows-msvc` target:

```
cd Plugin~
cargo build --release
cp target/release/UnitySpout2.dll ../Runtime/Plugins/x86_64/
```

The C runtime is linked statically, so the DLL depends on system DLLs only.
`cargo test` runs the registry and D3D11 tests; `cargo run --release --example
harness -- <dll>` drives a DLL the way Unity does and dumps what a Spout
receiver would see.

## License

The UnitySpout2 code itself is released under the MIT license (see `LICENSE`).
It is based on code from the following projects:

- [KlakSpout](https://github.com/keijiro/KlakSpout) by Keijiro Takahashi
  (public domain / Unlicense); C# runtime and render-event interop design
- [Spout2 SDK](https://github.com/Spout-Official/Spout2) by Lynn Jarvis and
  contributors (BSD 2-clause); the sender registry protocol in
  `Plugin~/src/spout.rs` is a Rust port of its sender-name handling
