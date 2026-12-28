using UdonSharp;

public class Button : UdonSharpBehaviour
{
    public Turntable turntable;

    public override void Interact()
    {
        turntable.turning = !turntable.turning;
    }
}
