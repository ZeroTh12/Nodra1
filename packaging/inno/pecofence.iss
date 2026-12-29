; Compile through scripts/make-windows.ps1 using the shared release payload.
#ifndef PayloadDir
  #error PayloadDir is required
#endif
#ifndef AppVersion
  #error AppVersion is required
#endif
#ifndef Repository
  #error Repository is required
#endif
#define NumericVersion Copy(AppVersion, 1, Pos('-', AppVersion + '-') - 1)
#define ProductId "DayuanJiang.PecoFence"
#define ProductName "Nodra"
#define CurrentRunName "PecoFence"
#define LegacyRunName "openFence"
#define AppMutexNames "Local\PecoFence.SingleInstance,Local\openFence.SingleInstance"
; Integration tests compile this same script with an isolated identity. The public
; packaging command never sets TestIdentity; test installers must never be shipped.
#ifdef TestIdentity
  #define ProductId "PecoFence.InstallerTest." + TestIdentity
  #define ProductName "Nodra Installer Test " + TestIdentity
  #define CurrentRunName ProductId
  #define LegacyRunName ProductId + ".legacy"
  #define AppMutexNames "Local\" + ProductId
#endif

[Setup]
AppId={#ProductId}
AppName={#ProductName}
AppVersion={#AppVersion}
VersionInfoVersion={#NumericVersion}
AppPublisher=Nodra Project
AppPublisherURL=https://github.com/{#Repository}
AppSupportURL=https://github.com/{#Repository}/issues
AppUpdatesURL=https://github.com/{#Repository}/releases
; The default folder is the folder of the copy that is already on this PC: the running
; instance (a portable copy included), then any registered install (HKCU/HKLM, both
; views, current and legacy AppIds). Only when nothing is found does it fall back to
; the per-user Programs folder.
DefaultDirName={code:GetDefaultDir}
DefaultGroupName={#ProductName}
; Always offer the destination page: the user picks the default folder or types their own.
DisableDirPage=no
PrivilegesRequired=lowest
UsePreviousAppDir=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19045
SetupIconFile=..\..\crates\app\assets\pecofence.ico
UninstallDisplayIcon={app}\pecofence.exe
OutputBaseFilename=pecofence-v{#AppVersion}-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; No [Setup] AppMutex: it would abort with a dialog before the script can close a
; running app. InitializeSetup asks the app to leave through its own update-close
; path instead (silent for the updater, no prompt for the user), and waits for the
; instance mutex to be released before anything is removed or overwritten.
SetupMutex=Local\{#ProductId}.Setup
; The app/watchdog must restore desktop icons through their normal exit path.
CloseApplications=no
RestartApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zh_CN"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "zh_TW"; MessagesFile: "compiler:Languages\ChineseTraditional.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "pt_BR"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; Explicit payload: never collect config, caches or arbitrary files from a checkout.
Source: "{#PayloadDir}\pecofence-watchdog.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\pecofence-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\LICENSE-WebView2Loader.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\UPGRADING.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\SKILL.md"; DestDir: "{app}"; Flags: ignoreversion
; Last: an update aborted halfway (a file in use) keeps the old app, which offers it again.
Source: "{#PayloadDir}\pecofence.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#ProductName}"; Filename: "{app}\pecofence.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\{#ProductName}"; Filename: "{app}\pecofence.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\pecofence.exe"; Description: "{cm:LaunchProgram,{#ProductName}}"; Flags: nowait postinstall skipifsilent
; The in-app updater runs setup silently and has exited: start the new version.
Filename: "{app}\pecofence.exe"; Flags: nowait; Check: RestartAfterUpdate

[CustomMessages]
en.AlreadyInstalled=Nodra is already installed in %1. To install it in another folder, uninstall it first.
zh_CN.AlreadyInstalled=Nodra 已经装在 %1。想换个位置，请先卸载。
zh_TW.AlreadyInstalled=Nodra 已經安裝在 %1。想換個位置，請先解除安裝。
ja.AlreadyInstalled=Nodra はすでに %1 にインストールされています。別のフォルダーに入れるには、先にアンインストールしてください。
ko.AlreadyInstalled=Nodra가 이미 %1에 설치되어 있습니다. 다른 폴더에 설치하려면 먼저 제거하세요.
de.AlreadyInstalled=Nodra ist bereits in %1 installiert. Um es in einen anderen Ordner zu installieren, deinstalliere es zuerst.
fr.AlreadyInstalled=Nodra est déjà installé dans %1. Pour l'installer dans un autre dossier, désinstallez-le d'abord.
es.AlreadyInstalled=Nodra ya está instalado en %1. Para instalarlo en otra carpeta, desinstálalo primero.
pt_BR.AlreadyInstalled=O Nodra já está instalado em %1. Para instalá-lo em outra pasta, desinstale-o primeiro.
ru.AlreadyInstalled=Nodra уже установлен в %1. Чтобы установить его в другую папку, сначала удалите его.
en.InvalidDestination=This folder already contains other files. Choose an empty folder, or the folder that already contains Nodra.
zh_CN.InvalidDestination=这个文件夹里已经有别的文件了。请选一个空文件夹，或者原来放 Nodra 的文件夹。
zh_TW.InvalidDestination=這個資料夾裡已經有其他檔案。請選一個空資料夾，或原本放 Nodra 的資料夾。
ja.InvalidDestination=このフォルダーには別のファイルがあります。空のフォルダーか、Nodra が入っているフォルダーを選んでください。
ko.InvalidDestination=이 폴더에는 이미 다른 파일이 있습니다. 빈 폴더나 Nodra가 들어 있는 폴더를 선택하세요.
de.InvalidDestination=Dieser Ordner enthält bereits andere Dateien. Wähle einen leeren Ordner oder den Ordner, in dem Nodra schon liegt.
fr.InvalidDestination=Ce dossier contient déjà d'autres fichiers. Choisissez un dossier vide ou celui qui contient déjà Nodra.
es.InvalidDestination=Esta carpeta ya tiene otros archivos. Elige una carpeta vacía o la que ya contiene Nodra.
pt_BR.InvalidDestination=Esta pasta já tem outros arquivos. Escolha uma pasta vazia ou a que já contém o Nodra.
ru.InvalidDestination=В этой папке уже есть другие файлы. Выберите пустую папку или ту, где уже лежит Nodra.
en.NewerVersion=A newer version of Nodra is already installed. Uninstall it first to install this older version. Your settings and fences are kept.
zh_CN.NewerVersion=已经装了更新的 Nodra。要装这个旧版本，请先卸载。设置和栅栏都会保留。
zh_TW.NewerVersion=已經安裝了較新的 Nodra。要安裝這個舊版本，請先解除安裝。設定和圍欄都會保留。
ja.NewerVersion=新しいバージョンの Nodra がインストールされています。この古いバージョンを入れるには、先にアンインストールしてください。設定とフェンスは残ります。
ko.NewerVersion=더 최신 버전의 Nodra가 설치되어 있습니다. 이 이전 버전을 설치하려면 먼저 제거하세요. 설정과 펜스는 그대로 남습니다.
de.NewerVersion=Eine neuere Version von Nodra ist bereits installiert. Um diese ältere Version zu installieren, deinstalliere sie zuerst. Deine Einstellungen und Bereiche bleiben erhalten.
fr.NewerVersion=Une version plus récente de Nodra est déjà installée. Pour installer cette version plus ancienne, désinstallez-la d'abord. Vos réglages et vos groupes sont conservés.
es.NewerVersion=Ya hay una versión más reciente de Nodra instalada. Para instalar esta versión anterior, desinstálala primero. Tus ajustes y grupos se conservan.
pt_BR.NewerVersion=Uma versão mais recente do Nodra já está instalada. Para instalar esta versão anterior, desinstale-a primeiro. Suas configurações e grupos são mantidos.
ru.NewerVersion=Уже установлена более новая версия Nodra. Чтобы установить старую версию, сначала удалите новую. Настройки и области сохранятся.
en.DeleteUserData=Delete your settings and fences data too? Choose No to keep them (they are reused if you reinstall).
zh_CN.DeleteUserData=是否同时删除你的设置和栅栏数据？选择「否」会保留它们（重新安装后仍会使用）。
zh_TW.DeleteUserData=是否同時刪除你的設定和柵欄資料？選「否」會保留它們（重新安裝後仍會使用）。
ja.DeleteUserData=設定とフェンスのデータも削除しますか？「いいえ」を選ぶと残ります（再インストール後も使われます）。
ko.DeleteUserData=설정과 펜스 데이터도 삭제할까요? '아니요'를 선택하면 유지됩니다(재설치 후에도 사용됨).
de.DeleteUserData=Einstellungen und Bereichsdaten ebenfalls löschen? Wähle „Nein", um sie zu behalten (sie werden bei einer Neuinstallation weiterverwendet).
fr.DeleteUserData=Supprimer aussi vos réglages et vos groupes ? Choisissez « Non » pour les conserver (ils seront réutilisés après réinstallation).
es.DeleteUserData=¿Eliminar también tus ajustes y grupos? Elige «No» para conservarlos (se reutilizarán al reinstalar).
pt_BR.DeleteUserData=Excluir também suas configurações e grupos? Escolha «Não» para mantê-los (serão reutilizados após reinstalar).
ru.DeleteUserData=Удалить также настройки и области? Выберите «Нет», чтобы сохранить их (они будут использованы после переустановки).

[Code]
const
  UninstallRoot = 'Software\Microsoft\Windows\CurrentVersion\Uninstall';
  LeafCurrent = '{#ProductId}_is1';
  UninstallKey = UninstallRoot + '\' + LeafCurrent;
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  ControlWindowClass = 'PecoFence.Control';
  WM_QUERYENDSESSION = $0011;
  WM_ENDSESSION = $0016;
  ENDSESSION_CLOSEAPP = $00000001;
  PathSep = '|';

var
  Updating, Installed, OldRemoved: Boolean;
  { Detection result: every folder an earlier copy was installed into, PathSep-separated. }
  PreviousDirs, PreviousDir: String;
  DetectionDone: Boolean;

function OpenProcess(Access: DWORD; Inherit: BOOL; Pid: DWORD): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Milliseconds: DWORD): DWORD;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';
procedure Sleep(Milliseconds: DWORD);
  external 'Sleep@kernel32.dll stdcall';
function FindWindowW(ClassName: String; WindowName: String): THandle;
  external 'FindWindowW@user32.dll stdcall';
function PostMessageW(Wnd: THandle; Msg: DWORD; WParam: DWORD; LParam: DWORD): BOOL;
  external 'PostMessageW@user32.dll stdcall';
function GetWindowThreadProcessId(Wnd: THandle; var ProcessId: DWORD): DWORD;
  external 'GetWindowThreadProcessId@user32.dll stdcall';
function QueryFullProcessImageNameW(Process: THandle; Flags: DWORD; ExeName: String;
  var Size: DWORD): BOOL;
  external 'QueryFullProcessImageNameW@kernel32.dll stdcall';

{ ---------------------------------------------------------------- previous install }

{ Walks a PathSep-separated list one entry at a time: the entry is cut off the front of
  List. Character by character, because Pos is unreliable on non-ASCII paths and a
  user folder is often named in the user's own language. }
function NextEntry(var List: String): String;
var
  I: Integer;
begin
  for I := 1 to Length(List) do
    if Copy(List, I, 1) = PathSep then begin
      Result := Copy(List, 1, I - 1);
      Delete(List, 1, I);
      exit;
    end;
  Result := List;
  List := '';
end;

function AlreadyListed(const Dir: String): Boolean;
var
  Remaining, Part: String;
begin
  Result := False;
  Remaining := PreviousDirs;
  while Remaining <> '' do begin
    Part := NextEntry(Remaining);
    if CompareText(Part, Dir) = 0 then begin
      Result := True;
      exit;
    end;
  end;
end;

{ Adds `Dir` to the folder list once, keeping the first one as the preferred folder (the
  one a silent upgrade installs into). Only folders that really hold a Nodra copy are
  taken: a registration left behind after the folder was deleted by hand must not pin
  anything. }
procedure AddCandidateDir(const Dir: String);
var
  D: String;
begin
  D := RemoveBackslashUnlessRoot(Trim(Dir));
  if (D = '') or (Length(D) <= 3) or not DirExists(D) then
    exit;
  if not (FileExists(AddBackslash(D) + 'pecofence.exe') or
    FileExists(AddBackslash(D) + 'unins000.exe')) then
    exit;
  if AlreadyListed(D) then
    exit;
  if PreviousDirs = '' then
    PreviousDirs := D
  else
    PreviousDirs := PreviousDirs + PathSep + D;
  if PreviousDir = '' then
    PreviousDir := D;
end;

{ Path of the running instance, portable copies included: the folder it was started
  from is the folder to upgrade in place. }
function RunningAppDir: String;
var
  Wnd: THandle;
  Pid: DWORD;
  Proc: THandle;
  Buf: String;
  Size: DWORD;
begin
  Result := '';
  Wnd := FindWindowW(ControlWindowClass, 'Nodra');
  if Wnd = 0 then
    Wnd := FindWindowW(ControlWindowClass, 'PecoFence');
  if Wnd = 0 then
    exit;
  Pid := 0;
  GetWindowThreadProcessId(Wnd, Pid);
  if Pid = 0 then
    exit;
  Proc := OpenProcess($1000 { PROCESS_QUERY_LIMITED_INFORMATION }, False, Pid);
  if Proc = 0 then
    exit;
  Size := 1024;
  Buf := StringOfChar(#0, Size);
  if QueryFullProcessImageNameW(Proc, 0, Buf, Size) then
    Result := ExtractFileDir(Copy(Buf, 1, Size));
  CloseHandle(Proc);
end;

function UnquotedPath(S: String): String;
begin
  Result := Trim(S);
  if Copy(Result, 1, 1) = '"' then begin
    Delete(Result, 1, 1);
    while (Result <> '') and (Copy(Result, Length(Result), 1) = '"') do
      Delete(Result, Length(Result), 1);
  end;
end;

function RegistryString(RootKey: Integer; const Leaf, Value: String): String;
begin
  Result := '';
  RegQueryStringValue(RootKey, UninstallRoot + '\' + Leaf, Value, Result);
end;

{ Every installer identity and, for each, the folder its registration or its uninstaller
  points at. `InstallLocation` is authoritative; `UninstallString` covers registrations
  written before the app published that value. }
procedure ScanLeaf(RootKey: Integer; const Leaf: String);
var
  Dir: String;
begin
  Dir := RegistryString(RootKey, Leaf, 'InstallLocation');
  AddCandidateDir(Dir);
  Dir := RegistryString(RootKey, Leaf, 'UninstallString');
  if Dir <> '' then
    AddCandidateDir(ExtractFileDir(UnquotedPath(Dir)));
end;

procedure ScanUninstallHive(RootKey: Integer);
begin
  ScanLeaf(RootKey, LeafCurrent);
#ifndef TestIdentity
  { Production setups also adopt a copy installed by one of the older identities. The
    test identity must only ever see its own registration. }
  ScanLeaf(RootKey, 'DayuanJiang.PecoFence_is1');
  ScanLeaf(RootKey, 'openFence_is1');
#endif
end;

{ Every installed copy on this PC: the running one, then HKCU/HKLM 32- and 64-bit. }
procedure DetectPreviousInstall;
begin
  if DetectionDone then
    exit;
  DetectionDone := True;
  PreviousDirs := '';
  PreviousDir := '';
#ifndef TestIdentity
  { A portable copy has no registration: the running app is the only trace of it. }
  AddCandidateDir(RunningAppDir);
#endif
  ScanUninstallHive(HKCU);
  ScanUninstallHive(HKLM32);
  if IsWin64 then
    ScanUninstallHive(HKLM64);
#ifdef TestIdentity
  { The integration test hands in a leftover copy here, standing in for one that the
    production build finds through the legacy registrations. }
  AddCandidateDir(ExpandConstant('{param:EXTRAINSTALL|}'));
#endif
  Log(Format('previous copies: %s', [PreviousDirs]));
end;

{ The default folder comes from GetDefaultDir above: inheriting the existing folder is
  what makes an upgrade an upgrade instead of a second installation next to the old one. }
function GetDefaultDir(Param: String): String;
begin
  DetectPreviousInstall;
  if PreviousDir <> '' then
    Result := PreviousDir
  else
    Result := ExpandConstant('{localappdata}\Programs\{#ProductName}');
end;

{ /UPDATE=<pid>,<pid>...: started by Nodra's updater, which exits right away. Wait, 30 s
  at most in all, until it, its watchdogs and its instance lock are gone, so no file is
  in use. Every pid is opened first, so one that exits early cannot be reused by another
  process meanwhile. }
{ Asks a running instance to leave through its own update-close path, the same one
  Restart Manager triggers: WM_QUERYENDSESSION saves the config and shows the real
  desktop icons, WM_ENDSESSION with ENDSESSION_CLOSEAPP then quits as the tray's
  exit item does. The watchdog sees the clean-exit marker gone and exits without
  restarting the old build. Afterwards the instance mutex must be free. }
procedure CloseRunningAppGracefully;
var
  Wnd: THandle;
  I: Integer;
begin
  if CheckForMutexes('{#AppMutexNames}') then begin
    Wnd := FindWindowW(ControlWindowClass, 'Nodra');
    if Wnd = 0 then
      Wnd := FindWindowW(ControlWindowClass, 'PecoFence');
    if Wnd <> 0 then begin
      PostMessageW(Wnd, WM_QUERYENDSESSION, 0, 0);
      Sleep(800);
      PostMessageW(Wnd, WM_ENDSESSION, 1, ENDSESSION_CLOSEAPP);
      Log('asked the running app to close for the update');
    end;
    for I := 1 to 100 do begin
      if not CheckForMutexes('{#AppMutexNames}') then
        break;
      Sleep(100);
    end;
  end;
end;

function InitializeSetup: Boolean;
var
  Pids: String;
  Comma, Count, I, Round: Integer;
  Processes: array of THandle;
  Waiting: Boolean;
begin
  { Before anything else (and before any in-use file is touched): ask a running
    instance to leave through its own update-close path and wait for it. }
#ifndef TestIdentity
  CloseRunningAppGracefully;
#endif
  Result := True;
  Pids := ExpandConstant('{param:UPDATE|}');
  Updating := Pids <> '';
  Count := 0;
  while Pids <> '' do begin
    Comma := Pos(',', Pids);
    if Comma = 0 then
      Comma := Length(Pids) + 1;
    SetArrayLength(Processes, Count + 1);
    Processes[Count] := OpenProcess($00100000 { SYNCHRONIZE }, False, StrToIntDef(Copy(Pids, 1, Comma - 1), 0));
    if Processes[Count] <> 0 then
      Count := Count + 1;
    Delete(Pids, 1, Comma);
  end;
  if Updating then begin
    for Round := 0 to 300 do begin
      Waiting := CheckForMutexes('{#AppMutexNames}');
      for I := 0 to Count - 1 do
        if WaitForSingleObject(Processes[I], 0) <> 0 then
          Waiting := True;
      if not Waiting or (Round = 300) then begin
        Log(Format('Update: waited %d ms for Nodra to exit', [Round * 100]));
        Break;
      end;
      Sleep(100);
    end;
  end;
  for I := 0 to Count - 1 do
    CloseHandle(Processes[I]);
  { A running instance that did not leave through its own close path must not be
    overwritten: abort before any file is touched, just like an AppMutex refusal. }
  if CheckForMutexes('{#AppMutexNames}') then begin
    Log('Nodra is still running; setup stopped before touching any file');
    if not WizardSilent then
      MsgBox(FmtMessage(SetupMessage(msgSetupAppRunningError), ['{#ProductName}']), mbError, MB_OK);
    Result := False;
  end else
    Result := True;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    Installed := True;
end;

{ Test installers carry the real app: they log the restart instead of running it. }
function StartApp(const Executable: String): Boolean;
#ifndef TestIdentity
var
  Code: Integer;
#endif
begin
#ifdef TestIdentity
  Log('Test identity: would start ' + Executable);
  Result := False;
#else
  Result := ExecAsOriginalUser(Executable, '', '', SW_SHOWNORMAL, ewNoWait, Code);
#endif
end;

function RestartAfterUpdate: Boolean;
begin
  Result := Updating;
#ifdef TestIdentity
  if Result then
    StartApp(ExpandConstant('{app}\pecofence.exe'));
  Result := False;
#endif
end;

{ An update that failed or was cancelled must not leave the user without Nodra (unless it
  never exited: then it is still running). }
procedure DeinitializeSetup;
var
  PreviousDir: String;
begin
  if Updating and not Installed and not CheckForMutexes('{#AppMutexNames}') and
    RegQueryStringValue(HKCU, UninstallKey, 'InstallLocation', PreviousDir) and
    FileExists(AddBackslash(PreviousDir) + 'pecofence.exe') then
    StartApp(AddBackslash(PreviousDir) + 'pecofence.exe');
end;

function SameDirectory(const Left, Right: String): Boolean;
begin
  Result := CompareText(RemoveBackslashUnlessRoot(ExpandFileName(Left)),
    RemoveBackslashUnlessRoot(ExpandFileName(Right))) = 0;
end;

{ The uninstaller of a copy in Dir, restored to unins000.exe after an upgrade that
  could not overwrite it, hence the search instead of one fixed name. }
function AnyUninstaller(const Dir: String): String;
var
  I: Integer;
  Number: String;
begin
  Result := '';
  for I := 0 to 99 do begin
    Number := IntToStr(I);
    while Length(Number) < 3 do
      Number := '0' + Number;
    if FileExists(AddBackslash(Dir) + 'unins' + Number + '.exe') then begin
      Result := AddBackslash(Dir) + 'unins' + Number + '.exe';
      exit;
    end;
  end;
end;

{ Uninstalls the previous release with its own unins000.exe, silently and without
  any user interaction, before this one is installed. The configuration lives
  outside the install folder and survives both. Returns True when the previous
  release was removed (its uninstall key is gone afterwards). }
function RemovePreviousRelease: Boolean;
var
  Remaining, Dir, UninstCmd, Registered, PreviousVersion: String;
  PreviousNumber, NewNumber: Int64;
  ExitCode, Tries: Integer;
  Newer: Boolean;
begin
  Result := False;
  DetectPreviousInstall;
  { Never uninstall a newer release to install an older one over it. }
  Newer := False;
  if RegQueryStringValue(HKCU, UninstallKey, 'DisplayVersion', PreviousVersion) then
    if StrToVersion(PreviousVersion, PreviousNumber) and
      StrToVersion('{#NumericVersion}', NewNumber) then
      Newer := ComparePackedVersion(PreviousNumber, NewNumber) > 0;
  if Newer then begin
    Log('a newer release is installed; not removing it');
    exit;
  end;
  { Prefer the uninstaller the registration names (it knows the shortcuts, startup value
    and registry entries it wrote). Any other copy a registration or the running app
    points at is removed as well: after this, no old build is left on the PC. }
  Registered := RegistryString(HKCU, LeafCurrent, 'UninstallString');
  if PreviousDirs = '' then
    exit;
  Remaining := PreviousDirs;
  while Remaining <> '' do begin
    Dir := NextEntry(Remaining);
    UninstCmd := '';
    if (Registered <> '') and
      SameDirectory(ExtractFileDir(UnquotedPath(Registered)), Dir) then
      UninstCmd := UnquotedPath(Registered)
    else
      UninstCmd := AnyUninstaller(Dir);
    if (UninstCmd <> '') and FileExists(UninstCmd) then begin
      Log(Format('removing the copy in %s with %s', [Dir, UninstCmd]));
      ExitCode := -1;
      if Exec(UninstCmd, '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART', '', SW_SHOWNORMAL,
        ewWaitUntilTerminated, ExitCode) then
        Result := Result or (ExitCode = 0);
      { Inno's uninstaller starts a temporary copy of itself and that copy does the
        work, so the exit above comes long before the files are gone. Wait for the
        uninstaller to delete itself; installing over files it still holds and deletes
        would race (and leave unins000.exe, unins001.exe, ... behind). }
      for Tries := 0 to 150 do begin
        if AnyUninstaller(Dir) = '' then
          break;
        Sleep(100);
      end;
      Log(Format('previous-release uninstaller exit code: %d', [ExitCode]));
    end else
      Log(Format('previous copy in %s has no uninstaller', [Dir]));
    { A folder this setup does not install into (a copy registered by an older identity,
      an extracted ZIP the user started, ...) must not keep a stale build behind. Only
      folders that held our executable get here, and the new folder is left to [Files]. }
    if not SameDirectory(Dir, ExpandConstant('{app}')) and
      FileExists(AddBackslash(Dir) + 'pecofence.exe') then begin
      Log(Format('deleting the leftover copy in %s', [Dir]));
      DelTree(Dir, True, True, True);
      Result := True;
    end;
  end;
end;

function DirectoryHasEntries(const Path: String): Boolean;
var
  Entry: TFindRec;
begin
  Result := False;
  if FindFirst(AddBackslash(Path) + '*', Entry) then begin
    try
      repeat
        if (Entry.Name <> '.') and (Entry.Name <> '..') then begin
          Result := True;
          Break;
        end;
      until not FindNext(Entry);
    finally
      FindClose(Entry);
    end;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  RegisteredDir, PreviousVersion: String;
  PreviousNumber, NewNumber: Int64;
begin
  Result := '';
  OldRemoved := False;
  DetectPreviousInstall;

#ifndef TestIdentity
  { A running instance would keep files and locks busy through both the old
    uninstaller and this install. }
  CloseRunningAppGracefully;
#endif
  { The install folder is the folder the existing copy lives in (GetDefaultDir). A
    different folder would leave the old copy behind and put a second installation next
    to it: refuse instead of scattering copies. }
  if (PreviousDir <> '') and not SameDirectory(PreviousDir, ExpandConstant('{app}')) then begin
    Result := FmtMessage(CustomMessage('AlreadyInstalled'), [RemoveBackslashUnlessRoot(PreviousDir)]);
    Exit;
  end;

  { A registration whose folder was deleted by hand no longer pins the location. }
  if RegQueryStringValue(HKCU, UninstallKey, 'InstallLocation', RegisteredDir) and
    DirExists(RegisteredDir) then
    if RegQueryStringValue(HKCU, UninstallKey, 'DisplayVersion', PreviousVersion) then begin
      { Compare the numeric release version; prerelease suffixes do not affect ordering. }
      if Pos('-', PreviousVersion) > 0 then
        PreviousVersion := Copy(PreviousVersion, 1, Pos('-', PreviousVersion) - 1);
      if StrToVersion(PreviousVersion, PreviousNumber) and
        StrToVersion('{#NumericVersion}', NewNumber) then
        if ComparePackedVersion(PreviousNumber, NewNumber) > 0 then
          Result := CustomMessage('NewerVersion');
    end;
  if Result <> '' then
    Exit;

  OldRemoved := RemovePreviousRelease;

  { A folder the ZIP was extracted into is upgraded in place; unrelated files are not.
    After RemovePreviousRelease the emptied folder is the old install location, so a
    leftover unrelated file must not block the reinstall. }
  if (not OldRemoved) and DirectoryHasEntries(ExpandConstant('{app}')) and
    not FileExists(ExpandConstant('{app}\pecofence.exe')) then
    Result := CustomMessage('InvalidDestination');
end;

procedure RemoveOwnedStartupValue(const Name: String);
var
  Command, Executable: String;
begin
  Executable := ExpandConstant('{app}\pecofence.exe');
  if RegQueryStringValue(HKCU, RunKey, Name, Command) then
    if (CompareText(Trim(Command), Executable) = 0) or
      (CompareText(Trim(Command), '"' + Executable + '"') = 0) then
      RegDeleteValue(HKCU, RunKey, Name);
end;

{ Removes the logon startup task the app registers in Task Scheduler. Leaving it behind would
  make a reinstalled copy start from a task that points at a deleted executable, and the task
  would silently fail at every sign-in. `schtasks` is a system tool; a failure here is not
  worth stopping the uninstall over, so the exit code is ignored. }
procedure RemoveStartupTask;
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\schtasks.exe'),
    '/Delete /TN {#CurrentRunName} /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

{ Deletes the user's settings/fences (%APPDATA%\PecoFence and the pre-rename
  %APPDATA%\OpenFence) plus the local cache (%LOCALAPPDATA%\PecoFence: logs, crash
  dumps and the WebView2 profile). Only ever called on an interactive uninstall that
  the user explicitly confirmed; never during a silent upgrade. }
procedure RemoveUserData;
begin
  DelTree(ExpandConstant('{userappdata}\PecoFence'), True, True, True);
  DelTree(ExpandConstant('{userappdata}\OpenFence'), True, True, True);
  DelTree(ExpandConstant('{localappdata}\PecoFence'), True, True, True);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then begin
    RemoveOwnedStartupValue('{#CurrentRunName}');
    RemoveOwnedStartupValue('{#LegacyRunName}');
    RemoveStartupTask;
#ifndef TestIdentity
    { Offer to also wipe settings/fences on a manual uninstall. Silent
      uninstalls (the in-app updater removes the previous release with
      /VERYSILENT /SUPPRESSMSGBOXES) get the default answer "No", which keeps
      the data for the upgrade. }
    if SuppressibleMsgBox(CustomMessage('DeleteUserData'), mbConfirmation,
      MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      RemoveUserData;
#endif
  end;
  if CurUninstallStep = usDone then
    Log('Nodra uninstall cleanup completed');
end;
