using WixToolset.Dtf.WindowsInstaller;

public static class UpgradeActions
{
    [CustomAction]
    public static ActionResult RestoreInstallation(Session session)
    {
        var previous = new Installation();
        if (previous.Restore(session)) previous.Apply(session);
        return ActionResult.Success;
    }
}
