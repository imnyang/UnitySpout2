using UnityEngine;
using UnityEngine.Rendering;
using System.Runtime.InteropServices;
using System;

namespace UnitySpout2 {

// Must match the event IDs in Plugin~/src/lib.rs
enum EventID
{
    UpdateSender,
    CloseSender,
    UpdateReceiver,
    CloseReceiver
}

// Layout must match EventData in Plugin~/src/lib.rs
[StructLayout(LayoutKind.Sequential)]
struct EventData
{
    public IntPtr instancePointer;
    public IntPtr texturePointer;

    public EventData(IntPtr instance, IntPtr texture)
    {
        instancePointer = instance;
        texturePointer = texture;
    }

    public EventData(IntPtr instance)
    {
        instancePointer = instance;
        texturePointer = IntPtr.Zero;
    }
}

class EventKicker : IDisposable
{
    public EventKicker(EventData data)
      => _dataMem = GCHandle.Alloc(data, GCHandleType.Pinned);

    public void UpdateData(IntPtr instance, IntPtr texture)
      => Marshal.StructureToPtr(
          new EventData(instance, texture), _dataMem.AddrOfPinnedObject(), false);

    public void Dispose()
      => MemoryPool.FreeOnEndOfFrame(_dataMem);

    public void IssuePluginEvent(EventID eventID)
    {
        if (_cmdBuffer == null)
            _cmdBuffer = new CommandBuffer();
        else
            _cmdBuffer.Clear();

        _cmdBuffer.IssuePluginEventAndData
          (Plugin.GetRenderEventCallback(),
           (int)eventID, _dataMem.AddrOfPinnedObject());

        Graphics.ExecuteCommandBuffer(_cmdBuffer);
    }

    static CommandBuffer _cmdBuffer;
    GCHandle _dataMem;
}

}
