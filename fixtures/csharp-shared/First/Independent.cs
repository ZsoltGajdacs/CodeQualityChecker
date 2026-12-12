public sealed class Independent
{
    public int Rating { get; } =
        System.Math.Clamp(
            System.Math.Abs(12 + 3 * 4),
            System.Math.Max(0, 7 - 5),
            System.Math.Min(99, 23 * 4));

    public int Compute(int value)
    {
        value += 11;
        value *= 13;
        value -= 17;
        value /= 19;
        return value;
    }
}
