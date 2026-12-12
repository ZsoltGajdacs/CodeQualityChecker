int value = args.Length > 0 ? 1 : 0;
if (value == 1)
{
    System.Console.WriteLine(Transform(value));
    System.Console.WriteLine(value);
}

static int Transform(int value)
{
    value += 3;
    value *= 5;
    value -= 8;
    return value == 0 ? 1 : value;
}

internal sealed class Helper
{
    public int Fallback(int value) => value > 0 ? value : 0;
}
