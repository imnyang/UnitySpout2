using System;
using System.Runtime.InteropServices;
using UnityEngine;
using IntPtr = System.IntPtr;

namespace UnitySpout2 {

// Receives the texture of a Spout sender. Windows Direct3D 11/12 only;
// unsupported platforms leave IsAvailable false.
public sealed class SpoutReceiver : IDisposable
{
    // Follows the sender with the given name, or the active sender if null or empty.
    public SpoutReceiver(string senderName = null)
    {
        _requested = senderName ?? "";

        if (!SpoutSender.CheckEnvironment()) return;

        try
        {
            _plugin = Plugin.CreateReceiver(_requested);
            if (_plugin == IntPtr.Zero)
            {
                Debug.LogError("UnitySpout2: failed to create receiver");
                return;
            }

            MemoryPool.Initialize();
            _event = new EventKicker(new EventData(_plugin));
        }
        catch (Exception e)
        {
            Debug.LogError($"UnitySpout2: failed to initialize receiver: {e}");
            _plugin = IntPtr.Zero;
        }
    }

    public bool IsAvailable => _plugin != IntPtr.Zero;

    // True while a sender is found.
    public bool IsConnected { get; private set; }

    // Name of the connected sender, or null.
    public string SenderName => IsConnected ? _senderName : null;

    // The received frame. It is (re)allocated by Update when the sender changes
    // size or format, so don't cache it across frames. Null until a sender has
    // been seen; keeps the last frame after the sender goes away.
    public RenderTexture Texture => _texture;

    // Call once per frame from the main thread. Copies the latest frame into
    // Texture on the render thread; returns true if a frame was requested.
    public bool Update()
    {
        if (_event == null) return false;

        var connected = Plugin.GetReceiverInfo(_plugin, out var info) != 0;
        IsConnected = connected;
        if (!connected) return false;

        if (_texture == null || info.generation != _generation)
        {
            _generation = info.generation;
            _senderName = ReadName(buffer => Plugin.GetReceiverSenderName(_plugin, buffer, NameBufferSize));

            if (!TryGetFormat(info.format, out var format))
            {
                if (!_warned)
                    Debug.LogWarning($"UnitySpout2: unsupported sender texture format (DXGI {info.format})");
                _warned = true;
                return false;
            }
            _warned = false;

            if (_texture == null || _texture.width != info.width ||
                _texture.height != info.height || _texture.format != format)
            {
                if (_texture != null) Destroy(_texture);
                _texture = new RenderTexture((int)info.width, (int)info.height, 0, format);
                _texture.Create();
            }
        }

        if (_texture == null) return false;

        _event.UpdateData(_plugin, _texture.GetNativeTexturePtr());
        _event.IssuePluginEvent(EventID.UpdateReceiver);
        return true;
    }

    // Names of all senders currently running.
    public static string[] GetSenderNames()
    {
        if (!SpoutSender.CheckEnvironment()) return new string[0];
        try
        {
            var count = Plugin.CountSenders();
            var names = new string[count];
            for (var i = 0; i < count; i++)
            {
                var index = i;
                names[i] = ReadName(buffer => Plugin.GetSenderName(index, buffer, NameBufferSize)) ?? "";
            }
            return names;
        }
        catch (DllNotFoundException)
        {
            return new string[0];
        }
    }

    bool _disposed;

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;

        if (_plugin != IntPtr.Zero)
        {
            try
            {
                // Native receiver destruction must run on the render thread.
                _event.IssuePluginEvent(EventID.CloseReceiver);

                // Keep interop memory alive until the queued close event has run.
                _event.Dispose();
            }
            catch (DllNotFoundException)
            {
                // The native plugin is already gone (application shutdown).
            }

            _plugin = IntPtr.Zero;
            _event = null;
        }

        if (_texture != null)
        {
            Destroy(_texture);
            _texture = null;
        }
        IsConnected = false;
    }

    ~SpoutReceiver()
    {
        if (_plugin != IntPtr.Zero)
            Debug.LogWarning("UnitySpout2: receiver was not disposed");
    }

    const int NameBufferSize = 256;

    string _requested;
    IntPtr _plugin;
    EventKicker _event;
    RenderTexture _texture;
    string _senderName;
    uint _generation;
    bool _warned;

    static void Destroy(UnityEngine.Object o)
    {
        if (Application.isPlaying) UnityEngine.Object.Destroy(o);
        else UnityEngine.Object.DestroyImmediate(o);
    }

    // Names are ANSI strings, as in other Spout applications.
    static string ReadName(Func<IntPtr, int> read)
    {
        var buffer = Marshal.AllocHGlobal(NameBufferSize);
        try
        {
            return read(buffer) > 0 ? Marshal.PtrToStringAnsi(buffer) : null;
        }
        finally
        {
            Marshal.FreeHGlobal(buffer);
        }
    }

    // DXGI_FORMAT -> RenderTextureFormat. Format 0 is a DirectX 9 sender (A8R8G8B8).
    static bool TryGetFormat(uint dxgi, out RenderTextureFormat format)
    {
        switch (dxgi)
        {
            case 28: case 29: format = RenderTextureFormat.ARGB32; return true;       // R8G8B8A8
            case 0: case 87: case 91: format = RenderTextureFormat.BGRA32; return true; // B8G8R8A8
            case 10: format = RenderTextureFormat.ARGBHalf; return true;              // R16G16B16A16_FLOAT
            case 2: format = RenderTextureFormat.ARGBFloat; return true;              // R32G32B32A32_FLOAT
            case 24: format = RenderTextureFormat.ARGB2101010; return true;           // R10G10B10A2
            case 11: format = RenderTextureFormat.ARGB64; return true;                // R16G16B16A16_UNORM
            default: format = default; return false;
        }
    }
}

}
