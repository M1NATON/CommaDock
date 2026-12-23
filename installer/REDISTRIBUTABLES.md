# Installer redistribution

The application is MIT-licensed. The installer uses Inno Setup (copyright Jordan Russell and Martijn Laan): [official project](https://jrsoftware.org/isinfo.php), [license](https://github.com/jrsoftware/issrc/blob/main/license.txt). The complete compiler license is copied into the installation. The compiler itself is not included.

The four unmodified, Microsoft-signed **x64 Microsoft Visual C++ 14.x runtime DLLs** are copied from the licensed Visual Studio installation's `VC/Redist/MSVC/<version>/x64/Microsoft.VC143.CRT` folder. This is application-local deployment; it does not install a system-wide redistributable or change Windows. These DLLs are not covered by the MIT application license. Redistribution is subject to Microsoft's license terms and REDIST list:

- https://learn.microsoft.com/visualstudio/releases/2022/redistribution
- https://learn.microsoft.com/cpp/windows/redistributing-visual-cpp-files
- https://learn.microsoft.com/cpp/windows/determining-which-dlls-to-redistribute

The installer includes the exact ONNX Runtime 1.22.0 notices, model provenance and notices, third-party Rust dependency notices and MPL-covered package sources. See the accompanying `notices` directory. The runtime and model bytes match the source repository's locked asset manifest.

Signed upstream runtime libraries do not constitute a signature for the installer itself. The project installer is currently unsigned; Windows SmartScreen may show a prompt. Do not disable system security to install an untrusted program.
