using UdonSharp;

public class Remote : UdonSharpBehaviour
{
    public Turntable turntable;

    public override void OnPickupUseDown()
    {
        turntable.turning = !turntable.turning;
    }
}
