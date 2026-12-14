using System.Runtime.InteropServices;

namespace Fuse.Pointing;

// The part of Windows UI Automation's COM client that Fuse calls. The managed client that ships with WPF has no timeouts.
// Members must stay in vtable order; SlotN keeps the place of a method that is not used. Numbers come from the type library in UIAutomationCore.dll.

[StructLayout(LayoutKind.Sequential)]
internal struct UiaRect { public int Left, Top, Right, Bottom; }

/// <summary>IUIAutomation2, including everything it inherits from IUIAutomation.</summary>
[ComImport, Guid("34723aff-0c9d-49d0-9896-7ab52df8cd8a"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IUiAutomation
{
    void Slot3(); void Slot4(); void Slot5(); void Slot6(); void Slot7(); void Slot8(); void Slot9();
    IUiaElement ElementFromHandleBuildCache(nint hwnd, IUiaCacheRequest cache);
    void Slot11(); void Slot12(); void Slot13(); void Slot14(); void Slot15(); void Slot16(); void Slot17();
    IUiaCondition ControlViewCondition { get; }
    void Slot19();
    IUiaCacheRequest CreateCacheRequest();
    void Slot21(); void Slot22(); void Slot23(); void Slot24(); void Slot25(); void Slot26(); void Slot27(); void Slot28();
    void Slot29(); void Slot30(); void Slot31(); void Slot32(); void Slot33(); void Slot34(); void Slot35(); void Slot36();
    void Slot37(); void Slot38(); void Slot39(); void Slot40(); void Slot41(); void Slot42(); void Slot43(); void Slot44();
    void Slot45(); void Slot46(); void Slot47(); void Slot48(); void Slot49(); void Slot50(); void Slot51(); void Slot52();
    void Slot53(); void Slot54(); void Slot55(); void Slot56(); void Slot57();
    int AutoSetFocus { get; set; }
    uint ConnectionTimeout { get; set; }
    uint TransactionTimeout { get; set; }
}

[ComImport, Guid("d22108aa-8ac5-49a5-837b-37bbb3d7591e"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IUiaElement
{
    void Slot3(); void Slot4(); void Slot5(); void Slot6(); void Slot7();
    IUiaElementArray? FindAllBuildCache(int scope, IUiaCondition condition, IUiaCacheRequest cache);
    void Slot9();
    object? GetCurrentPropertyValue(int property);
    void Slot11();
    object? GetCachedPropertyValue(int property);
    void Slot13(); void Slot14(); void Slot15(); void Slot16(); void Slot17(); void Slot18(); void Slot19(); void Slot20();
    void Slot21(); void Slot22(); void Slot23(); void Slot24(); void Slot25(); void Slot26(); void Slot27(); void Slot28();
    void Slot29(); void Slot30(); void Slot31(); void Slot32(); void Slot33(); void Slot34(); void Slot35(); void Slot36();
    void Slot37(); void Slot38(); void Slot39(); void Slot40(); void Slot41(); void Slot42(); void Slot43(); void Slot44();
    void Slot45(); void Slot46(); void Slot47(); void Slot48(); void Slot49(); void Slot50(); void Slot51(); void Slot52();
    int CachedControlType { get; }
    void Slot54();
    string? CachedName { [return: MarshalAs(UnmanagedType.BStr)] get; }
    void Slot56(); void Slot57(); void Slot58(); void Slot59(); void Slot60(); void Slot61(); void Slot62(); void Slot63();
    void Slot64(); void Slot65(); void Slot66(); void Slot67(); void Slot68(); void Slot69();
    int CachedIsOffscreen { get; }
    void Slot71(); void Slot72(); void Slot73(); void Slot74();
    UiaRect CachedBoundingRectangle { get; }
}

[ComImport, Guid("14314595-b4bc-4055-95f2-58f2e42c9855"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IUiaElementArray
{
    int Length { get; }
    IUiaElement GetElement(int index);
}

[ComImport, Guid("b32a92b5-bc25-4078-9c08-d7ee95c48e03"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IUiaCacheRequest
{
    void AddProperty(int property);
}

[ComImport, Guid("352ffba8-0973-437c-a61f-f64cafd81df9"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IUiaCondition;

internal static class Uia
{
    public const int BoundingRectangle = 30001, ControlType = 30003, Name = 30005, IsOffscreen = 30022, ValueValue = 30045,
        IsSelected = 30079, ToggleState = 30086;
    public const int ScopeChildren = 2;

    public static IUiAutomation Create(TimeSpan timeout)
    {
        var type = Type.GetTypeFromCLSID(new Guid("e22ad333-b25f-460c-83d0-0581107395c9"), throwOnError: true)!;
        var uia = (IUiAutomation)Activator.CreateInstance(type)!;
        // Otherwise reading a control may move the user's keyboard focus.
        uia.AutoSetFocus = 0;
        var ms = (uint)Math.Max(1, timeout.TotalMilliseconds);
        uia.ConnectionTimeout = ms;
        uia.TransactionTimeout = ms;
        return uia;
    }
}
