# The Rust transport calls Session methods and owns its sender field via JNI.
-keep class dev.axial.rd.Session { *; }
