using Cqc.CSharp;
using Xunit;

namespace Cqc.Tests;

public sealed class StaticMsBuildConditionTests
{
    [Theory]
    [InlineData(null, true)]
    [InlineData(" '$(Configuration)' == 'DEBUG' ", true)]
    [InlineData("'$(configuration)' != 'Release'", true)]
    [InlineData("'$(GodotTargetPlatform)' == 'android'", false)]
    [InlineData("'$(PresentationProbe)' == 'true' Or '$(Configuration)' == 'Debug'", true)]
    [InlineData("'one' == 'one' Or 'two' == 'three' And 'one' != 'one'", true)]
    [InlineData("('one' == 'one' Or 'two' == 'three') And 'one' != 'one'", false)]
    [InlineData("(\"one\" != \"three\") aNd 'two' == 'two'", true)]
    [InlineData("'on' == 'true'", true)]
    [InlineData("'off' != 'no'", false)]
    [InlineData("'01' == '1'", null)]
    [InlineData("'0x10' == '16'", null)]
    [InlineData("'$(Unknown)' == ''", null)]
    [InlineData("'$(Unknown)' == '' Or 'one' == 'one'", true)]
    [InlineData("'$(Unknown)' == '' And 'one' != 'one'", false)]
    [InlineData("'$(Unknown)' == '' And 'one' == 'one'", null)]
    [InlineData("'$(Configuration).dll' == 'Debug.dll'", null)]
    [InlineData("'%20' == ' '", null)]
    [InlineData("Exists('file')", null)]
    [InlineData("('one' == 'one'", null)]
    [InlineData("'one' == 'one' trailing", null)]
    [InlineData("", null)]
    public void EvaluatesOnlySupportedStaticConditions(string? expression, bool? expected)
    {
        var properties = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            ["Configuration"] = "Debug",
            ["GodotTargetPlatform"] = "",
            ["PresentationProbe"] = ""
        };

        Assert.Equal(expected, StaticMsBuildCondition.Evaluate(expression, properties));
    }

    [Fact]
    public void RejectsExcessiveParenthesisNesting()
    {
        var expression = new string('(', 256) + "'one' == 'one'" + new string(')', 256);

        Assert.Null(StaticMsBuildCondition.Evaluate(expression, new Dictionary<string, string>()));
    }
}
