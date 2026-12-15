using System;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Diagnostics;
using System.Windows.Forms;
using System.Linq;
using Microsoft.Win32;
class Setup {
 const string Version="__VERSION__";
 static bool test;
 static string root, link, key;
 static string Quote(string s){return "\""+s+"\"";}
 static void DeletePackage(string folder){
  if(!File.Exists(Path.Combine(folder,".bars-package")))return;
  if((File.GetAttributes(folder)&FileAttributes.ReparsePoint)!=0)throw new IOException("Unexpected directory link");
  foreach(var item in Directory.GetFileSystemEntries(folder, "*",SearchOption.TopDirectoryOnly)){
   if((File.GetAttributes(item)&FileAttributes.ReparsePoint)!=0)throw new IOException("Unexpected link");
  }
  Directory.Delete(folder,true);
 }
 static void Shortcut(string exe){
  dynamic shell=Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
  dynamic l=shell.CreateShortcut(link);
  l.TargetPath=exe;l.WorkingDirectory=Path.GetDirectoryName(exe);l.Arguments="";l.IconLocation=exe+",0";l.Save();
 }
 [STAThread]static int Main(string[] args){
  test=args.Contains("--qa");
  bool remove=args.Contains("--uninstall");
  string id=test?"Bars2InstallTest":"BarsRust2";
  root=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Programs",id);
  link=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs),test?id+".lnk":"Bars 2.lnk");
  key=@"Software\Microsoft\Windows\CurrentVersion\Uninstall\"+id;
  string current=Path.Combine(root,"Current"),backup=Path.Combine(root,"Previous");
  string exe=Path.Combine(current,"bars2.exe");
  string self=Assembly.GetExecutingAssembly().Location;
  try{
   if(!test&&MessageBox.Show(remove?"Remove Bars 2? Your settings will be kept.":"Install or upgrade Bars 2 for this account? Close Bars 2 first.","Bars "+Version,MessageBoxButtons.OKCancel)!=DialogResult.OK)return 1;
   foreach(var p in Process.GetProcessesByName("bars2")){
    if(p.MainModule.FileName.StartsWith(root+"\\",StringComparison.OrdinalIgnoreCase))throw new IOException("Close Bars 2, then retry.");
   }
   if(remove){
    DeletePackage(current);DeletePackage(backup);
    if(File.Exists(link))File.Delete(link);
    Registry.CurrentUser.DeleteSubKeyTree(key,false);
    if(!test){
     var clean=Path.Combine(root,"Setup.exe");
     if(File.Exists(clean)){
      var ps=new ProcessStartInfo("powershell.exe","-NoProfile -NonInteractive -Command \"Wait-Process -Id "+Process.GetCurrentProcess().Id+" -ErrorAction SilentlyContinue; Remove-Item -LiteralPath (Join-Path $env:LOCALAPPDATA 'Programs\\BarsRust2\\Setup.exe') -ErrorAction SilentlyContinue\"");
      ps.CreateNoWindow=true;ps.UseShellExecute=false;Process.Start(ps);
     }
    }
    return 0;
   }
   Directory.CreateDirectory(root);
   string stage=Path.Combine(root,Guid.NewGuid().ToString("N"));
   Directory.CreateDirectory(stage);
   File.WriteAllText(Path.Combine(stage,".bars-package"),Version);
   var setup=Path.Combine(root,"Setup.exe");
   try{
    using(var stream=Assembly.GetExecutingAssembly().GetManifestResourceStream("BarsPackage.zip"))
    using(var zip=new ZipArchive(stream,ZipArchiveMode.Read))zip.ExtractToDirectory(stage);
    if(!File.Exists(Path.Combine(stage,"bars2.exe")))throw new IOException("Incomplete package");
    DeletePackage(backup);
    if(Directory.Exists(current)){
     if(!File.Exists(Path.Combine(current,".bars-package")))throw new IOException("Unrecognized installation folder");
     Directory.Move(current,backup);
    }
    try{
     Directory.Move(stage,current);
     if(!test&&self!=setup)File.Copy(self,setup,true);
     Shortcut(exe);
     using(var reg=Registry.CurrentUser.CreateSubKey(key)){
      reg.SetValue("DisplayName",test?id:"Bars 2");
      reg.SetValue("DisplayVersion",Version);
      reg.SetValue("InstallLocation",current);
      reg.SetValue("DisplayIcon",exe);
      reg.SetValue("UninstallString",Quote(test?self:setup)+" --uninstall"+(test?" --qa":""));
     }
     using(var run=Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run",true)){
      if(run!=null)foreach(var n in run.GetValueNames()){
       var val=run.GetValue(n) as string;
       if(val!=null&&val.TrimStart('"').StartsWith(root+"\\",StringComparison.OrdinalIgnoreCase)&&val.Contains("bars2.exe"))run.SetValue(n,Quote(exe)+" --background");
      }
     }
    }catch{
     DeletePackage(current);
     if(Directory.Exists(backup)){Directory.Move(backup,current);Shortcut(exe);}
     throw;
    }
    DeletePackage(backup);
   }finally{DeletePackage(stage);}
   if(!test)Process.Start(exe,"");
   return 0;
  }catch(Exception e){if(test)Console.Error.WriteLine(e);else MessageBox.Show(e.Message,"Bars");return 2;}
 }
}

