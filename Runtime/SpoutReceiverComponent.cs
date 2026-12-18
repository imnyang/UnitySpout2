using UnityEngine;

namespace UnitySpout2 {

// Receives a Spout sender. Add it to any GameObject and read ReceivedTexture,
// or let it feed a Renderer's material or a RenderTexture.
[AddComponentMenu("Spout/Spout Receiver")]
public sealed class SpoutReceiverComponent : MonoBehaviour
{
    [Tooltip("Sender to receive. Leave empty to follow the active sender.")]
    [SerializeField] string _senderName = "";

    [Tooltip("Renderer whose material shows the received texture (optional).")]
    [SerializeField] Renderer _targetRenderer;

    [Tooltip("Shader texture property set on the target renderer.")]
    [SerializeField] string _targetProperty = "_MainTex";

    [Tooltip("RenderTexture the frame is copied into (optional).")]
    [SerializeField] RenderTexture _targetTexture;

    public string SenderName
    {
        get => _senderName;
        set { _senderName = value; Restart(); }
    }

    // The received frame; reallocated when the sender changes size, so read it each frame.
    public Texture ReceivedTexture => _receiver?.Texture;

    public bool IsConnected => _receiver != null && _receiver.IsConnected;

    // Name of the sender currently received, or null.
    public string ConnectedSenderName => _receiver?.SenderName;

    SpoutReceiver _receiver;
    MaterialPropertyBlock _block;

    void OnEnable()
    {
        _receiver = new SpoutReceiver(_senderName);
        if (!_receiver.IsAvailable) enabled = false;
    }

    void OnDisable()
    {
        _receiver?.Dispose();
        _receiver = null;

        if (_targetRenderer != null && _block != null)
        {
            _block.Clear();
            _targetRenderer.SetPropertyBlock(_block);
        }
    }

    void Restart()
    {
        if (!isActiveAndEnabled) return;
        _receiver?.Dispose();
        _receiver = new SpoutReceiver(_senderName);
    }

    void Update()
    {
        if (_receiver == null) return;
        _receiver.Update();

        var texture = _receiver.Texture;
        if (texture == null) return;

        if (_targetTexture != null)
            Graphics.Blit(texture, _targetTexture);

        if (_targetRenderer != null)
        {
            if (_block == null) _block = new MaterialPropertyBlock();
            _targetRenderer.GetPropertyBlock(_block);
            _block.SetTexture(_targetProperty, texture);
            _targetRenderer.SetPropertyBlock(_block);
        }
    }
}

}
