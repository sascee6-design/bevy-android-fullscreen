---
name: bevy-0.20-fullscreen-android
description: Android NativeActivity and Bevy 0.20.1 application maintenance.
---
# Bevy Android

The application pins Bevy 0.20.1 to its upstream Git revision and selects plugins explicitly. NativeActivity uses the Android fullscreen theme and the NDK fullscreen window flag. System navigation can remain visible: hiding it fully normally requires Android framework APIs. Do not claim physical device validation without an actual run. Android 7 devices may lack a compatible graphics backend. UI uses Bevy 0.20 nodes and native text; the Launch control is deliberately inert.
