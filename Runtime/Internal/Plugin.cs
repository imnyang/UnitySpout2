using System.Runtime.InteropServices;
using IntPtr = System.IntPtr;

namespace UnitySpout2 {

// Layout must match ReceiverInfo in Plugin~/src/receiver.rs
[StructLayout(LayoutKind.Sequential)]
struct ReceiverInfo
{
    public int connected;
    public uint width;
    public uint height;
    public uint format; // DXGI_FORMAT
    public uint generation;
}

static class Plugin
{
#if UNITY_EDITOR_WIN || UNITY_STANDALONE_WIN

    [DllImport("UnitySpout2")]
    public static extern IntPtr GetRenderEventCallback();

    [DllImport("UnitySpout2")]
    public static extern IntPtr CreateSender(string name, int width, int height);

    [DllImport("UnitySpout2")]
    public static extern IntPtr CreateReceiver(string name);

    [DllImport("UnitySpout2")]
    public static extern int GetReceiverInfo(IntPtr receiver, out ReceiverInfo info);

    [DllImport("UnitySpout2")]
    public static extern int GetReceiverSenderName(IntPtr receiver, IntPtr buffer, int length);

    [DllImport("UnitySpout2")]
    public static extern int CountSenders();

    [DllImport("UnitySpout2")]
    public static extern int GetSenderName(int index, IntPtr buffer, int length);

#else

    public static IntPtr GetRenderEventCallback()
      => IntPtr.Zero;

    public static IntPtr CreateSender(string name, int width, int height)
      => IntPtr.Zero;

    public static IntPtr CreateReceiver(string name)
      => IntPtr.Zero;

    public static int GetReceiverInfo(IntPtr receiver, out ReceiverInfo info)
    {
        info = default;
        return 0;
    }

    public static int GetReceiverSenderName(IntPtr receiver, IntPtr buffer, int length)
      => 0;

    public static int CountSenders()
      => 0;

    public static int GetSenderName(int index, IntPtr buffer, int length)
      => 0;

#endif
}

}
