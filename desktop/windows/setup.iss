[Setup]
AppId=com.github.mvriu5.diffy
AppName=Diffy
AppVersion={#DiffyVersion}
DefaultDirName={localappdata}\Programs\Diffy
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=Diffy.ico
UninstallDisplayIcon={app}\diffy.exe
OutputDir=..\target\msix
OutputBaseFilename=Diffy-Windows-X64-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "..\target\msix\portable\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{userprograms}\Diffy"; Filename: "{app}\diffy.exe"

[Run]
Filename: "{app}\diffy.exe"; Description: "Launch Diffy"; Flags: nowait postinstall skipifsilent
