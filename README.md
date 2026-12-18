# UnitySpout2

Spout2 sender plugin for Unity. It shares Unity textures with other applications
(OBS via the Spout2 plugin, TouchDesigner, Resolume, etc.) through GPU shared
memory on Windows.

- Windows only, Direct3D 11 and Direct3D 12 (D3D12 goes through D3D11On12)
- GPU texture sharing without CPU readback or video encoding
- Sender only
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

`SpoutSender` is a plain C# class; it doesn't need a `GameObject`.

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

Notes:

- The texture format should be `ARGB32` / `R8G8B8A8` (`R8G8B8A8_UNORM`).
- On unsupported platforms or graphics APIs the sender remains unavailable
  (`IsAvailable == false`) and logs the unsupported environment.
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
