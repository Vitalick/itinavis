using System;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Security.Cryptography;

internal static class VisualCpp
{
    // Resolved from https://aka.ms/vc14/vc_redist.x64.exe. Pin the verified
    // Microsoft download so a redirect cannot change what runs as admin.
    const string Sha256 = "7ACA0477C32519E54D888102ECF02495C8C05F83D61858A73BF75958DDC29835";
    const string Url = "https://download.visualstudio.microsoft.com/download/pr/c5d455ba-0384-409f-a5c4-c8faba4b0205/"
                       + Sha256 + "/VC_redist.x64.exe";

    public static bool Installed
    {
        get { return File.Exists(Path.Combine(Environment.SystemDirectory, "vcruntime140.dll")); }
    }

    public static bool Install(Action onVerified)
    {
        if (Installed) return true;
        var folder = Directory.CreateDirectory(Path.Combine(Path.GetTempPath(), "Itinavis-" + Guid.NewGuid().ToString("N")));
        string path = Path.Combine(folder.FullName, "VC_redist.x64.exe");
        try
        {
            ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
            using (var client = new WebClient()) client.DownloadFile(Url, path);
            using (var file = File.OpenRead(path))
            using (var sha = SHA256.Create())
            {
                if (BitConverter.ToString(sha.ComputeHash(file)).Replace("-", "") != Sha256)
                    throw new InvalidDataException("VC_redist.x64.exe: SHA-256");
                onVerified();
                using (var process = Process.Start(new ProcessStartInfo(path, "/install /norestart")
                       { UseShellExecute = true, WorkingDirectory = folder.FullName }))
                {
                    process.WaitForExit();
                    return Installed;
                }
            }
        }
        finally
        {
            try { File.Delete(path); folder.Delete(); }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
        }
    }
}
