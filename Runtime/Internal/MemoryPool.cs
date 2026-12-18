using UnityEngine.LowLevel;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;

namespace UnitySpout2 {

// Defers freeing pinned event data until the end of the frame.
static class MemoryPool
{
    public static void FreeOnEndOfFrame(GCHandle gch)
      => _toBeFreed.Push(gch);

    static Stack<GCHandle> _toBeFreed = new Stack<GCHandle>();

    static void OnEndOfFrame()
    {
        while (_toBeFreed.Count > 0) _toBeFreed.Pop().Free();
    }

    static bool _initialized;

    static MemoryPool() => InsertPlayerLoopSystem();

    // Mod loaders can bypass the usual initialization order.
    internal static void Initialize()
    {
        if (_initialized) return;
        _initialized = true;
        InsertPlayerLoopSystem();
    }

    static void InsertPlayerLoopSystem()
    {
        var customSystem = new PlayerLoopSystem()
          { type = typeof(MemoryPool), updateDelegate = OnEndOfFrame };

        var playerLoop = PlayerLoop.GetCurrentPlayerLoop();

        if (playerLoop.subSystemList == null) return;
        foreach (var phase in playerLoop.subSystemList)
            if (phase.subSystemList != null)
                foreach (var sub in phase.subSystemList)
                    if (sub.type == typeof(MemoryPool)) return;

        for (var i = 0; i < playerLoop.subSystemList.Length; i++)
        {
            ref var phase = ref playerLoop.subSystemList[i];
            if (phase.type == typeof(UnityEngine.PlayerLoop.PostLateUpdate))
            {
                phase.subSystemList = phase.subSystemList
                  .Concat(new [] { customSystem }).ToArray();
                break;
            }
        }

        PlayerLoop.SetPlayerLoop(playerLoop);
    }

}

}
