using System.Runtime.InteropServices;
using IntPtr = System.IntPtr;

namespace UnitySpout2 {

static class Plugin
{
#if UNITY_EDITOR_WIN || UNITY_STANDALONE_WIN

    [DllImport("UnitySpout2")]
    public static extern IntPtr GetRenderEventCallback();

    [DllImport("UnitySpout2")]
    public static extern IntPtr CreateSender(string name, int width, int height);

#else

    public static IntPtr GetRenderEventCallback()
      => IntPtr.Zero;

    public static IntPtr CreateSender(string name, int width, int height)
      => IntPtr.Zero;

#endif
}

}
