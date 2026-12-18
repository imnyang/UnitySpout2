using System;
using System.Runtime.InteropServices;
using UnityEngine;
using UnityEngine.Rendering;
using IntPtr = System.IntPtr;

namespace UnitySpout2 {

// Windows Direct3D 11/12 only; unsupported platforms leave IsAvailable false.
public sealed class SpoutSender : IDisposable
{
    public string Name => _name;

    public bool IsAvailable => _plugin != IntPtr.Zero;

    string _name;
    IntPtr _plugin;
    EventKicker _event;
    static bool _loadFailed;

    public SpoutSender(string name, Texture texture)
    {
        _name = name;

        if (!CheckEnvironment()) return;

        try
        {
            // RenderTexture has no native pointer until Create() succeeds.
            if (texture is RenderTexture rt && !rt.IsCreated()) rt.Create();

            _plugin = Plugin.CreateSender(name, texture.width, texture.height);
            if (_plugin == IntPtr.Zero)
            {
                Debug.LogError($"UnitySpout2: failed to create sender '{name}'");
                return;
            }

            MemoryPool.Initialize();

            _event = new EventKicker(
                new EventData(_plugin, texture.GetNativeTexturePtr()));

            _event.IssuePluginEvent(EventID.UpdateSender);
        }
        catch (Exception e)
        {
            Debug.LogError($"UnitySpout2: failed to initialize sender '{name}': {e}");
            _plugin = IntPtr.Zero;
        }
    }

    public void Update(Texture texture)
    {
        if (_event == null) return;

        // Texture recreation invalidates the previous native pointer.
        _event.UpdateData(_plugin, texture ? texture.GetNativeTexturePtr() : IntPtr.Zero);
        _event.IssuePluginEvent(EventID.UpdateSender);
    }

    internal static bool CheckEnvironment()
    {
        if (_loadFailed) return false;

        if (!IsSupportedPlatform())
        {
            _loadFailed = true;
            Debug.Log("UnitySpout2: not supported on this platform");
            return false;
        }

        var gfx = SystemInfo.graphicsDeviceType;
        if (gfx != GraphicsDeviceType.Direct3D11 && gfx != GraphicsDeviceType.Direct3D12)
        {
            _loadFailed = true;
            Debug.Log($"UnitySpout2: graphics device {gfx} is not supported");
            return false;
        }

        return true;
    }

    static bool IsSupportedPlatform()
    {
        switch (Application.platform)
        {
            case RuntimePlatform.WindowsPlayer:
            case RuntimePlatform.WindowsEditor:
                return true;
            default:
                return false;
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
                // Native sender destruction must run on the render thread.
                _event.IssuePluginEvent(EventID.CloseSender);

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
    }

    ~SpoutSender()
    {
        if (_plugin != IntPtr.Zero)
            Debug.LogWarning($"UnitySpout2: sender '{_name}' was not disposed");
    }

}

}
