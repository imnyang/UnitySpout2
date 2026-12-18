using System.Collections;
using UnityEngine;

namespace UnitySpout2 {

// Sends a Camera or a Texture to Spout. Add it to any GameObject.
[AddComponentMenu("Spout/Spout Sender")]
public sealed class SpoutSenderComponent : MonoBehaviour
{
    [Tooltip("Name shown in the source list of receiver applications.")]
    [SerializeField] string _senderName = "Unity Spout";

    [Tooltip("Texture to send. Takes priority over the camera.")]
    [SerializeField] Texture _sourceTexture;

    [Tooltip("Camera to send. If it has no target texture, one is created and assigned.")]
    [SerializeField] Camera _sourceCamera;

    [Tooltip("Size of the texture created for a camera without a target texture.")]
    [SerializeField] Vector2Int _captureSize = new Vector2Int(1920, 1080);

    public string SenderName
    {
        get => _senderName;
        set { _senderName = value; Restart(); }
    }

    public Texture SourceTexture
    {
        get => _sourceTexture;
        set { _sourceTexture = value; }
    }

    public Camera SourceCamera
    {
        get => _sourceCamera;
        set { _sourceCamera = value; }
    }

    public bool IsAvailable => _sender != null && _sender.IsAvailable;

    SpoutSender _sender;
    Texture _sendingTexture;
    RenderTexture _cameraTexture;
    Camera _cameraWithTexture;
    Coroutine _loop;
    static readonly WaitForEndOfFrame EndOfFrame = new WaitForEndOfFrame();

    void OnEnable()
      => _loop = StartCoroutine(Capture());

    void OnDisable()
    {
        if (_loop != null) StopCoroutine(_loop);
        _loop = null;
        Release();
    }

    void OnValidate()
    {
        _captureSize.x = Mathf.Max(1, _captureSize.x);
        _captureSize.y = Mathf.Max(1, _captureSize.y);
    }

    void Restart()
    {
        if (isActiveAndEnabled) Release();
    }

    IEnumerator Capture()
    {
        while (true)
        {
            yield return EndOfFrame;

            var texture = ResolveTexture();
            if (texture == null || string.IsNullOrEmpty(_senderName)) continue;

            // A resized texture needs a new sender.
            if (_sender != null && (texture != _sendingTexture ||
                texture.width != _sendingWidth || texture.height != _sendingHeight))
            {
                _sender.Dispose();
                _sender = null;
            }

            if (_sender == null)
            {
                _sender = new SpoutSender(_senderName, texture);
                _sendingTexture = texture;
                _sendingWidth = texture.width;
                _sendingHeight = texture.height;
                if (!_sender.IsAvailable) { enabled = false; yield break; }
            }

            _sender.Update(texture);
        }
    }

    int _sendingWidth, _sendingHeight;

    Texture ResolveTexture()
    {
        if (_sourceTexture != null) return _sourceTexture;
        if (_sourceCamera == null) return null;

        if (_sourceCamera.targetTexture != null && _sourceCamera.targetTexture != _cameraTexture)
            return _sourceCamera.targetTexture;

        if (_cameraTexture == null)
        {
            _cameraTexture = new RenderTexture(_captureSize.x, _captureSize.y, 24, RenderTextureFormat.ARGB32);
            _cameraTexture.Create();
        }
        _cameraWithTexture = _sourceCamera;
        _sourceCamera.targetTexture = _cameraTexture;
        return _cameraTexture;
    }

    void Release()
    {
        _sender?.Dispose();
        _sender = null;
        _sendingTexture = null;

        if (_cameraWithTexture != null && _cameraWithTexture.targetTexture == _cameraTexture)
            _cameraWithTexture.targetTexture = null;
        _cameraWithTexture = null;

        if (_cameraTexture != null)
        {
            Destroy(_cameraTexture);
            _cameraTexture = null;
        }
    }

    static void Destroy(Object o)
    {
        if (Application.isPlaying) Object.Destroy(o);
        else Object.DestroyImmediate(o);
    }
}

}
