/// A segment travels to the paired host as base64 inside one relay envelope of
/// 1 MiB, which holds about 24 seconds of 16 kHz mono PCM16.
const mobileAiDictationSegmentDuration = Duration(seconds: 20);
