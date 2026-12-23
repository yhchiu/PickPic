# 錄影的聲音與暫停

狀態：0.4.0 完成。設計見 [ADR 3](../../../adr/0003-recording-sound.md)。

未做：

- 硬體編碼。各家顯示卡的編碼器不同，需要實機才能驗證。
- 在 PickPic 裡挑選音訊裝置；目前使用系統預設的裝置。

原始需求：

- 系統音與麥克風：Windows 用 WASAPI（loopback 自 Vista 起可用），Linux 用 PulseAudio 或 PipeWire 的相容介面，交給 ffmpeg 編碼
- 暫停與繼續，影片中不留下空檔
- 開始前倒數、固定時長
- 可選的編碼（H.265、VP9）與硬體編碼
