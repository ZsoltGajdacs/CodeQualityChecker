using System.Globalization;
using System.Text.RegularExpressions;

namespace Cqc.CSharp;

/// <summary>Evaluates the condition syntax supported by source-only project analysis.</summary>
internal static partial class StaticMsBuildCondition
{
    public static bool? Evaluate(string? expression, IReadOnlyDictionary<string, string> properties) =>
        expression is null ? true : new Parser(expression, properties).Evaluate();

    [GeneratedRegex(@"\A\$\((?<name>[\p{L}\p{Nd}_]+)\)\z")]
    private static partial Regex PropertyReference();

    private readonly record struct Token(string Text, bool IsWord = false)
    {
        public static readonly Token Open = new("(");
        public static readonly Token Close = new(")");
        public static readonly Token And = new("And", IsWord: true);
        public static readonly Token Or = new("Or", IsWord: true);
        public static readonly Token Equal = new("==");
        public static readonly Token NotEqual = new("!=");

        public bool Matches(ReadOnlySpan<char> remaining)
        {
            if (!remaining.StartsWith(Text, StringComparison.OrdinalIgnoreCase)) return false;
            return !IsWord || !StartsWithIdentifier(remaining[Text.Length..]);
        }

        private static bool StartsWithIdentifier(ReadOnlySpan<char> remaining)
        {
            if (remaining.IsEmpty) return false;
            var next = remaining[0];
            return char.IsLetterOrDigit(next) || next == '_';
        }
    }

    private readonly record struct Operand(string Text)
    {
        private bool IsLiteral => Text.IndexOfAny(['$', '@', '%']) < 0;

        public Operand? Resolve(IReadOnlyDictionary<string, string> properties)
        {
            if (IsLiteral) return this;
            var reference = PropertyReference().Match(Text);
            if (!reference.Success) return null;
            if (!properties.TryGetValue(reference.Groups["name"].Value, out var property)) return null;
            var resolved = new Operand(property);
            return resolved.IsLiteral ? resolved : null;
        }

        public bool? Compare(Operand? other)
        {
            if (other is not { } right) return null;
            if (Text.Equals(right.Text, StringComparison.OrdinalIgnoreCase)) return true;
            if (BooleanValue is { } leftBoolean && right.BooleanValue is { } rightBoolean)
                return leftBoolean == rightBoolean;
            return LooksNumeric && right.LooksNumeric ? null : false;
        }

        private bool? BooleanValue => Text.ToLowerInvariant() switch
        {
            "true" or "on" or "yes" => true,
            "false" or "off" or "no" => false,
            _ => null
        };

        // MSBuild can coerce unlike strings to numbers before comparing them.
        private bool LooksNumeric =>
            decimal.TryParse(Text, NumberStyles.Float, CultureInfo.InvariantCulture, out _)
            || Text.StartsWith("0x", StringComparison.OrdinalIgnoreCase);
    }

    private sealed class Parser(string expression, IReadOnlyDictionary<string, string> properties)
    {
        private const int MaxNesting = 32;
        private int offset;
        private int nesting;
        private bool valid = true;

        internal bool? Evaluate()
        {
            var result = ReadOr();
            SkipWhitespace();
            return valid && offset == expression.Length ? result : null;
        }

        private bool? ReadOr()
        {
            var result = ReadAnd();
            while (Take(Token.Or))
                result |= ReadAnd();
            return result;
        }

        private bool? ReadAnd()
        {
            var result = ReadTerm();
            while (Take(Token.And))
                result &= ReadTerm();
            return result;
        }

        private bool? ReadTerm()
        {
            if (!Take(Token.Open)) return ReadComparison();
            if (nesting == MaxNesting) return Invalid();
            nesting++;
            var result = ReadOr();
            nesting--;
            return Take(Token.Close) ? result : Invalid();
        }

        private bool? ReadComparison()
        {
            var left = ReadOperand();
            var equal = Take(Token.Equal);
            if (!equal && !Take(Token.NotEqual)) return Invalid();
            var right = ReadOperand();
            var matches = left?.Compare(right);
            return equal ? matches : !matches;
        }

        private Operand? ReadOperand()
        {
            SkipWhitespace();
            if (offset >= expression.Length || expression[offset] is not ('\'' or '"'))
            {
                valid = false;
                return null;
            }
            var quote = expression[offset++];
            var end = expression.IndexOf(quote, offset);
            if (end < 0)
            {
                valid = false;
                return null;
            }
            var operand = new Operand(expression[offset..end]);
            offset = end + 1;
            return operand.Resolve(properties);
        }

        private bool Take(Token token)
        {
            if (!valid) return false;
            SkipWhitespace();
            if (!token.Matches(expression.AsSpan(offset))) return false;
            offset += token.Text.Length;
            return true;
        }

        private void SkipWhitespace()
        {
            while (offset < expression.Length && char.IsWhiteSpace(expression[offset])) offset++;
        }

        private bool? Invalid()
        {
            valid = false;
            return null;
        }
    }
}
