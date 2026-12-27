[Setup]
#ifdef Smoke
#define Classes "Software\" + Smoke
#define Menu "{app}\test-menu"
#define Desktop "{app}\test-desktop"
AppId={#Smoke}
CreateUninstallRegKey=no
UsePreviousAppDir=no
UsePreviousTasks=no
ChangesAssociations=no
#else
#define Classes "Software\Classes"
#define Menu "{group}"
#define Desktop "{autodesktop}"
AppId=vClothTool
ChangesAssociations=yes
#endif
AppName=vClothTool
AppVersion={#Version}
DefaultDirName={localappdata}\Programs\vClothTool
DefaultGroupName=vClothTool
PrivilegesRequired=lowest
MinVersion=10.0.17134
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern
DisableProgramGroupPage=yes
DisableWelcomePage=no
UninstallDisplayIcon={app}\vClothTool.exe
OutputBaseFilename=vclothtool-v{#Version}-windows-x64-setup
Compression=lzma2
SolidCompression=yes

[Tasks]
Name: desktop; Description: "Create a desktop shortcut"; Flags: unchecked
Name: associate; Description: "Add vClothTool to Open with for .vcloth projects"

[Files]
Source: "{#Payload}"; DestName: "vClothTool.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{#Menu}\vClothTool"; Filename: "{app}\vClothTool.exe"; WorkingDir: "{app}"
Name: "{#Desktop}\vClothTool"; Filename: "{app}\vClothTool.exe"; WorkingDir: "{app}"; Tasks: desktop

[Registry]
#ifdef Smoke
Root: HKCU; Subkey: "{#Classes}"; Flags: uninsdeletekey
#endif
Root: HKCU; Subkey: "{#Classes}\.vcloth\OpenWithProgids"; ValueType: string; ValueName: "vClothTool.Project"; ValueData: ""; Tasks: associate; Flags: uninsdeletevalue
Root: HKCU; Subkey: "{#Classes}\vClothTool.Project"; ValueType: string; ValueData: "vClothTool project"; Tasks: associate; Flags: uninsdeletekey
Root: HKCU; Subkey: "{#Classes}\vClothTool.Project\DefaultIcon"; ValueType: string; ValueData: """{app}\vClothTool.exe"",0"; Tasks: associate
Root: HKCU; Subkey: "{#Classes}\vClothTool.Project\shell\open\command"; ValueType: string; ValueData: """{app}\vClothTool.exe"" ""%1"""; Tasks: associate
Root: HKCU; Subkey: "{#Classes}\SystemFileAssociations\.vcloth\shell\vClothTool"; ValueType: string; ValueData: "Open with vClothTool"; Tasks: associate; Flags: uninsdeletekey
Root: HKCU; Subkey: "{#Classes}\SystemFileAssociations\.vcloth\shell\vClothTool\command"; ValueType: string; ValueData: """{app}\vClothTool.exe"" ""%1"""; Tasks: associate

[Run]
Filename: "{app}\vClothTool.exe"; Description: "Launch vClothTool"; Flags: postinstall nowait skipifsilent
