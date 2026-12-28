// Finds every construct of the scripts that the compiler does not handle, before anything is emitted.
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Operations;

namespace Civbb.ScriptCompiler;

sealed class Check
{
    // Unity and Udon events that would silently not happen. OnDestroy is not among them, nothing is ever destroyed (ADR 0308).
    static readonly HashSet<string> Events = new(StringComparer.Ordinal)
    {
        "Awake", "OnTriggerEnter", "OnTriggerStay", "OnTriggerExit", "OnCollisionEnter",
        "OnCollisionStay", "OnCollisionExit", "OnAnimatorMove", "OnAudioFilterRead",
    };

    readonly Compiler c;
    readonly Errors errors;

    public Check(Compiler c, Errors errors) { this.c = c; this.errors = errors; }

    void No(SyntaxNode at, string what) => errors.Add(at.GetLocation(), "not supported: " + what);

    public void Run()
    {
        foreach (var tree in c.Trees(Layer.Script))
        {
            var root = tree.GetRoot();
            var model = c.Model(root);
            foreach (var n in root.DescendantNodes())
            {
                Syntax(n, model);
                // the roots of executable code: their operations hold everything under them
                if (n is BaseMethodDeclarationSyntax or AccessorDeclarationSyntax
                    || n is ArrowExpressionClauseSyntax && n.Parent is PropertyDeclarationSyntax
                    || n is EqualsValueClauseSyntax && n.Parent is PropertyDeclarationSyntax or VariableDeclaratorSyntax { Parent.Parent: FieldDeclarationSyntax })
                {
                    var op = model.GetOperation(n);
                    if (op != null) Operations(op);
                }
            }
        }
    }

    // The one place `typeof` may stand in code: the argument of GetComponent.
    static bool SoughtType(SyntaxNode n) => n.Parent is ArgumentSyntax { Parent.Parent: InvocationExpressionSyntax call }
        && (call.Expression switch
        {
            MemberAccessExpressionSyntax m => m.Name,
            MemberBindingExpressionSyntax b => b.Name,
            var e => e as SimpleNameSyntax
        })?.Identifier.ValueText == "GetComponent";

    void Syntax(SyntaxNode n, SemanticModel model)
    {
        var what = n.Kind() switch
        {
            SyntaxKind.ForEachVariableStatement => "foreach",
            SyntaxKind.GotoStatement or SyntaxKind.GotoCaseStatement or SyntaxKind.GotoDefaultStatement => "goto",
            SyntaxKind.LabeledStatement => "label",
            SyntaxKind.TryStatement => "try",
            SyntaxKind.ThrowStatement or SyntaxKind.ThrowExpression => "throw",
            SyntaxKind.SimpleLambdaExpression or SyntaxKind.ParenthesizedLambdaExpression or SyntaxKind.AnonymousMethodExpression => "lambda",
            SyntaxKind.LocalFunctionStatement => "local function",
            SyntaxKind.NullableType => "nullable",
            SyntaxKind.TupleExpression or SyntaxKind.TupleType => "tuple",
            SyntaxKind.YieldReturnStatement or SyntaxKind.YieldBreakStatement => "yield",
            SyntaxKind.AwaitExpression => "await",
            SyntaxKind.LockStatement => "lock",
            SyntaxKind.UsingStatement => "using statement",
            SyntaxKind.CheckedStatement or SyntaxKind.CheckedExpression => "checked",
            SyntaxKind.UnsafeStatement or SyntaxKind.FixedStatement or SyntaxKind.PointerType => "unsafe code",
            SyntaxKind.StackAllocArrayCreationExpression => "stackalloc",
            SyntaxKind.QueryExpression => "query expression",
            SyntaxKind.RangeExpression or SyntaxKind.IndexExpression => "index or range",
            SyntaxKind.AnonymousObjectCreationExpression => "anonymous object",
            SyntaxKind.TypeOfExpression when n.FirstAncestorOrSelf<AttributeSyntax>() == null && !SoughtType(n) => "typeof",
            SyntaxKind.InterfaceDeclaration => "interface",
            SyntaxKind.RecordDeclaration => "record",
            SyntaxKind.InitAccessorDeclaration => "init accessor",
            SyntaxKind.IndexerDeclaration => "indexer",
            SyntaxKind.EventDeclaration or SyntaxKind.EventFieldDeclaration => "event",
            SyntaxKind.DelegateDeclaration => "delegate",
            SyntaxKind.DestructorDeclaration => "destructor",
            SyntaxKind.BaseConstructorInitializer or SyntaxKind.ThisConstructorInitializer => "constructor chaining",
            SyntaxKind.TypeParameterList => "generics",
            _ => null
        };
        if (what != null) { No(n, what); return; }
        switch (n)
        {
            case RefTypeSyntax r:
                No(n, r.Parent is MethodDeclarationSyntax or PropertyDeclarationSyntax ? "ref return" : "ref local");
                break;
            case ArrayRankSpecifierSyntax { Rank: > 1 }: No(n, "multi-dimensional array"); break;
            case ClassDeclarationSyntax k: Class(k, (INamedTypeSymbol)model.GetDeclaredSymbol(k)); break;
            case FieldDeclarationSyntax d:
                TypeAt(d.Declaration.Type, model);
                Synced(d, model);
                foreach (var v in d.Declaration.Variables)
                    if (model.GetDeclaredSymbol(v) is IFieldSymbol field && Compiler.Callback(field) is { } callback
                        && Compiler.CallbackProperty(field, callback) == null)
                        No(v, "FieldChangeCallback naming no settable property");
                break;
            case PropertyDeclarationSyntax p:
                TypeAt(p.Type, model);
                break;
            case AccessorDeclarationSyntax { Parent.Parent.Parent: StructDeclarationSyntax } a when a.IsKind(SyntaxKind.SetAccessorDeclaration)
                && a.Parent.Parent is PropertyDeclarationSyntax { Modifiers: var m } && !m.Any(SyntaxKind.StaticKeyword):
                No(a, "setter of a property of a struct");
                break;
            case VariableDeclarationSyntax v when v.Parent is not BaseFieldDeclarationSyntax: TypeAt(v.Type, model); break;
            case ParameterSyntax { Type: { } t }: TypeAt(t, model); break;
            case ForEachStatementSyntax e: TypeAt(e.Type, model); break;
            case MethodDeclarationSyntax m:
                TypeAt(m.ReturnType, model);
                // the text of a script as an object is its type's name
                if (m.Parent is ClassDeclarationSyntax && m.Identifier.Text == "ToString" && m.ParameterList.Parameters.Count == 0
                    && m.Modifiers.Any(SyntaxKind.OverrideKeyword)) No(m, "ToString of a script");
                if (m.Parent is ClassDeclarationSyntax && Events.Contains(m.Identifier.Text)) No(m, "event " + m.Identifier.Text);
                break;
            case ConstructorDeclarationSyntax k when k.Modifiers.Any(SyntaxKind.StaticKeyword): No(k, "static constructor"); break;
            case ConstructorDeclarationSyntax { Parent: ClassDeclarationSyntax }: No(n, "constructor of a script"); break;
            case StructDeclarationSyntax s when !Types.Fields((INamedTypeSymbol)model.GetDeclaredSymbol(s)).Any(): No(s, "struct without fields"); break;
        }
    }

    // What may be synced (ADR 0297), at the attribute.
    void Synced(FieldDeclarationSyntax d, SemanticModel model)
    {
        var at = d.AttributeLists.SelectMany(l => l.Attributes).FirstOrDefault(a => model.GetTypeInfo(a).Type?.Name == "UdonSyncedAttribute");
        if (at == null) return;
        foreach (var v in d.Declaration.Variables)
        {
            if (model.GetDeclaredSymbol(v) is not IFieldSymbol field || !Compiler.IsSynced(field) || Bad(field.Type) != null) continue;
            var mode = Compiler.Mode(field.ContainingType);
            var why = field.IsStatic || field.IsConst ? "synced static field"
                : !c.IsScript(field.ContainingType) ? "synced field of a struct"
                : mode is Compiler.ModeNone or Compiler.ModeNoVariableSync
                    ? "synced field in a class with " + (mode == Compiler.ModeNone ? "None" : "NoVariableSync")
                : CanSync(field.Type is IArrayTypeSymbol a ? a.ElementType : field.Type) ? null
                : "synced field of type " + field.Type.ToDisplayString();
            if (why != null) { No(at, why); return; }
        }
    }

    static bool CanSync(ITypeSymbol t) => t.TypeKind == TypeKind.Enum
        || t.SpecialType is >= SpecialType.System_Boolean and <= SpecialType.System_UInt64 or SpecialType.System_Single or SpecialType.System_String
        || t is { TypeKind: TypeKind.Struct, Name: "Vector2" or "Vector3" or "Vector4" or "Quaternion" or "Color" or "Color32", ContainingNamespace.Name: "UnityEngine" };

    void Class(ClassDeclarationSyntax n, INamedTypeSymbol t)
    {
        bool script = false;
        for (var b = t.BaseType; b != null; b = b.BaseType) script |= Compiler.IsBehaviour(b);
        if (t.Interfaces.Length > 0) No(n, "interface");
        else if (!script && !t.IsStatic) No(n, "class that is not a script");
    }

    void TypeAt(TypeSyntax at, SemanticModel model)
    {
        if (at is RefTypeSyntax r) at = r.Type;
        var t = model.GetTypeInfo(at).Type;
        if (t == null || t.TypeKind == TypeKind.Error || at is NullableTypeSyntax or TupleTypeSyntax) return;
        var bad = Bad(t);
        if (bad != null) No(at, bad);
    }

    // Why values of type t cannot be, or null.
    string Bad(ITypeSymbol t)
    {
        if (t is IArrayTypeSymbol a) return Bad(a.ElementType);
        switch (t.SpecialType)
        {
            case SpecialType.System_Double: return "double";
            case SpecialType.System_Decimal: return "decimal";
            case SpecialType.System_Void or SpecialType.System_String or SpecialType.System_Boolean or SpecialType.System_Char
                or SpecialType.System_SByte or SpecialType.System_Byte or SpecialType.System_Int16 or SpecialType.System_UInt16
                or SpecialType.System_Int32 or SpecialType.System_UInt32 or SpecialType.System_Int64 or SpecialType.System_UInt64
                or SpecialType.System_Single or SpecialType.System_Object: return null;
        }
        if (t.TypeKind == TypeKind.Enum || c.LayerOf(t) is Layer.Script or Layer.Pure or Layer.Extern) return null;
        return "type " + t.ToDisplayString();
    }

    void Operations(IOperation root)
    {
        foreach (var op in root.DescendantsAndSelf())
        {
            var at = op.Syntax;
            // a double or decimal inside another is one error
            if (op.Type?.SpecialType is SpecialType.System_Double or SpecialType.System_Decimal
                && op.Parent?.Type?.SpecialType != op.Type.SpecialType)
                No(at, op.Type.SpecialType == SpecialType.System_Double ? "double" : "decimal");
            Callbacks(op);
            switch (op)
            {
                case ISimpleAssignmentOperation { Target: IPropertyReferenceOperation { Property: { SetMethod: null, OverriddenProperty: null } } }:
                    No(at, "assignment to a get-only property");
                    break;
                case IConversionOperation v: Conversion(v); break;
                case IFieldReferenceOperation r when r.Field is { IsStatic: true, IsConst: false } && Later(r):
                    No(at, "static field of a later class in an initialiser");
                    break;
                case IForEachLoopOperation l: ForEach(l); break;
                case IIsTypeOperation t:
                    if (Untestable(t.ValueOperand.Type, t.TypeOperand) is { } no) No(at, "is of " + no);
                    break;
                case ISingleValueCaseClauseOperation { Parent.Parent: ISwitchOperation { Value.Type.SpecialType: SpecialType.System_Object } } k
                    when k.Value.ConstantValue is not { HasValue: true, Value: null }:
                    No(k.Value.Syntax, "pattern");
                    break;
                case IPatternOperation p: Pattern(p); break;
                // of a value type it would be a Nullable, unless nothing takes it
                case IConditionalAccessOperation q when q.Parent is not (IConditionalAccessOperation or IExpressionStatementOperation)
                    && q.Type is { IsValueType: true, SpecialType: not SpecialType.System_Void }:
                    No(at, "nullable");
                    break;
                case ICoalesceOperation o:
                    if (o.Value.Type is not { IsReferenceType: true }) No(at, "nullable");
                    // a script's address is not the number an engine type has
                    else if (c.IsScript(o.Value.Type) && !c.IsScript(o.Type) && o.Type.SpecialType != SpecialType.System_Object)
                        No(at, "a script as " + o.Type.ToDisplayString());
                    else ArrayAs(o.Value.Syntax, o.Value.Type, o.Type);
                    break;
                case ICoalesceAssignmentOperation a when a.Target.Type is not { IsReferenceType: true }: No(at, "nullable"); break;
                case IBinaryOperation b:
                    if (b.IsLifted) No(at, "nullable");
                    else if (b.OperatorMethod == null && b.OperatorKind is BinaryOperatorKind.Equals or BinaryOperatorKind.NotEquals
                        && ComparedWithObject(b) is { } other) No(at, "comparing object with " + other.Name);
                    else if (Mixed(b)) No(at, $"comparing {Body.Bare(b.LeftOperand).Type.Name} with {Body.Bare(b.RightOperand).Type.Name}");
                    else if (b.Type?.SpecialType == SpecialType.System_String) { Text(b.LeftOperand); Text(b.RightOperand); }
                    break;
                case ICompoundAssignmentOperation a when a.Type?.SpecialType == SpecialType.System_String: Text(a.Value); break;
                case ICompoundAssignmentOperation { Target.Type.SpecialType: SpecialType.System_Object }:
                    No(at, "compound assignment to an object");
                    break;
                case IInvocationOperation i: Invocation(i); break;
                case IInterpolationOperation hole:
                    if (hole.Alignment != null) No(at, "alignment");
                    else Value(hole.Expression, (string)hole.FormatString?.ConstantValue.Value);
                    break;
                case IPropertyReferenceOperation p when c.LayerOf(p.Property) == null:
                    var type = p.Property.ContainingType.SpecialType;
                    if (!(type == SpecialType.System_Array && p.Property.Name == "Length"
                        || type == SpecialType.System_String && (p.Property.Name == "Length" || p.Property.IsIndexer)))
                        No(at, p.Property.ContainingType.ToDisplayString() + "." + p.Property.Name);
                    break;
                case IFieldReferenceOperation r when c.LayerOf(r.Field) == null && !r.Field.IsConst && !r.Field.ContainingType.IsTupleType:
                    if (!(r.Field.ContainingType.SpecialType == SpecialType.System_String && r.Field.Name == "Empty"))
                        No(at, r.Field.ContainingType.ToDisplayString() + "." + r.Field.Name);
                    break;
                case IObjectCreationOperation n:
                    if (n.Initializer != null) No(at, "object initializer");
                    else if (c.IsScript(n.Type)) No(at, "new of a script class");
                    else if (c.LayerOf(n.Type) == null) No(at, "new " + n.Type.ToDisplayString());
                    break;
                case IMethodReferenceOperation or IDelegateCreationOperation: No(at, "delegate"); break;
            }
        }
    }

    // An engine object is boxed anew each time, so one compared with an object is never that object's: its type, or null.
    static ITypeSymbol ComparedWithObject(IBinaryOperation b)
    {
        if (b.LeftOperand.Type?.SpecialType != SpecialType.System_Object && b.RightOperand.Type?.SpecialType != SpecialType.System_Object)
            return null;
        // .NET compares two players as objects, the module their numbers
        if (Body.Players(b)) return null;
        return new[] { b.LeftOperand, b.RightOperand }.Where(o => !o.ConstantValue.HasValue).Select(o => Formats.Unboxed(o).Type)
            .FirstOrDefault(t => t != null && Types.IsHandle(t));
    }

    // Why `is` and `as` cannot tell whether a value of type `from` is a `to`, or null. Between scripts they can, between
    // engine types by the handle, and on an object by the class number, which an engine object has only of the static type
    // it was boxed under.
    string Untestable(ITypeSymbol from, ITypeSymbol to)
    {
        if (c.IsScript(from) && c.IsScript(to)) return null;
        if (Types.IsEngine(from) && Types.IsEngine(to) && !Unchecked(from, to)) return null;
        if (from.SpecialType != SpecialType.System_Object || Types.IsHandle(to)) return "an engine type";
        if (to is IArrayTypeSymbol { ElementType: { IsReferenceType: true, SpecialType: not (SpecialType.System_String or SpecialType.System_Object) } })
            return to.ToDisplayString();
        return Bad(to) == null ? null : to.ToDisplayString();
    }

    // A way down between engine types that the handle says nothing about, such as to Shader.
    bool Unchecked(ITypeSymbol from, ITypeSymbol to) =>
        Types.IsEngine(from) && Types.IsEngine(to) && !Compiler.IsA(from, to) && !c.IsTestable(to);

    // Arrays of references are one another's in .NET, but in an object[] an engine object would be a bare number, and a
    // script in an array of engine objects an address read as a handle. A new array without elements holds none yet, and no
    // one else has it as an array of scripts.
    // A way down would throw in .NET for another array, and an array here does not know its engine type: an error (ADR 0308).
    void ArrayAs(SyntaxNode at, ITypeSymbol from, ITypeSymbol to)
    {
        if (from is not IArrayTypeSymbol a || to is not IArrayTypeSymbol b) return;
        var (x, y) = (a.ElementType, b.ElementType);
        while (x is IArrayTypeSymbol i && y is IArrayTypeSymbol j) (x, y) = (i.ElementType, j.ElementType);
        if (y.SpecialType == SpecialType.System_Object && !SymbolEqualityComparer.Default.Equals(x, y) 
            || c.IsScript(x) && !c.IsScript(y) && at is not ArrayCreationExpressionSyntax { Initializer: null })
            No(at, $"an array of {a.ElementType.ToDisplayString()} as {to.ToDisplayString()}");
        else if (!Compiler.IsA(x, y)) No(at, $"a cast of {from.ToDisplayString()} to {to.ToDisplayString()}");
    }

    static bool IsFlags(ITypeSymbol t) => t.TypeKind == TypeKind.Enum && t.GetAttributes().Any(a => a.AttributeClass.Name == "FlagsAttribute");

    // Whether r stands in the initialiser of a static and names one that is initialised after it: the classes' in the
    // order they are declared in, not, as in C#, when one is first used.
    bool Later(IFieldReferenceOperation r)
    {
        IOperation o = r;
        while (o != null && o is not ISymbolInitializerOperation) o = o.Parent;
        ISymbol of = o switch
        {
            IFieldInitializerOperation f => f.InitializedFields[0],
            IPropertyInitializerOperation p => p.InitializedProperties[0],
            _ => null
        };
        if (of is not { IsStatic: true } || c.LayerOf(r.Field) != Layer.Script) return false;
        order ??= c.Declared(Layer.Script).ToList();
        return order.IndexOf(r.Field.ContainingType.OriginalDefinition) > order.IndexOf(of.ContainingType);
    }

    List<INamedTypeSymbol> order;

    // What a FieldChangeCallback field of another reference does not allow: all that writes it without its setter.
    void Callbacks(IOperation op)
    {
        switch (op)
        {
            case IAssignmentOperation a when Outside(a.Target, whole: false): Part(a.Target); break;
            case IIncrementOrDecrementOperation d when Outside(d.Target, whole: false): Part(d.Target); break;
            case IArgumentOperation { Parameter.RefKind: RefKind.Ref or RefKind.Out } r when Outside(r.Value, whole: true):
                No(r.Value.Syntax, "ref or out of a FieldChangeCallback field from outside");
                break;
            case IInvocationOperation { Instance: { } i } call when Types.IsStruct(call.TargetMethod.ContainingType) && Outside(i, whole: true)
                && c.IsCompiled(call.TargetMethod) && Body.WritesThis(c, call.TargetMethod):
                Part(i);
                break;
        }
        void Part(IOperation at) => No(at.Syntax, "writing a part of a FieldChangeCallback field from outside");
    }

    // Whether op lies in such a field; `whole`: or is one.
    static bool Outside(IOperation op, bool whole)
    {
        if (op is not IFieldReferenceOperation { Instance: { } i } r) return false;
        if (whole && i is not IInstanceReferenceOperation && Compiler.Callback(r.Field) != null) return true;
        return Types.IsStruct(r.Field.ContainingType) && Outside(i, whole: true);
    }

    // An object and its Transform have one number, and a script has an address: only references of one type compare.
    bool Mixed(IBinaryOperation b)
    {
        if (b.OperatorMethod?.ContainingType is not { Name: "Object", ContainingNamespace.Name: "UnityEngine" }) return false;
        var l = Body.Bare(b.LeftOperand).Type;
        var r = Body.Bare(b.RightOperand).Type;
        if (l == null || r == null || b.LeftOperand.ConstantValue.HasValue || b.RightOperand.ConstantValue.HasValue) return false; // null
        return c.IsScript(l) != c.IsScript(r) || !(Compiler.IsA(l, r) || Compiler.IsA(r, l));
    }

    // Body.Match knows these. All parts of a pattern look at the value as it is: only a type may be asked of what an
    // earlier part has said is one.
    void Pattern(IPatternOperation p)
    {
        var root = p;
        while (root.Parent is IPatternOperation up) root = up;
        bool narrowed = !SymbolEqualityComparer.Default.Equals(root.InputType, p.InputType);
        bool untyped = p.InputType.SpecialType == SpecialType.System_Object;
        switch (p)
        {
            case IDiscardPatternOperation or INegatedPatternOperation or IBinaryPatternOperation: break;
            case IRelationalPatternOperation when !narrowed: break;
            case IConstantPatternOperation k when !narrowed && (!untyped || k.Value.ConstantValue is { HasValue: true, Value: null }): break;
            case IDeclarationPatternOperation { MatchesNull: true } when !narrowed: break;
            case IDeclarationPatternOperation { MatchesNull: false } d: Class(d.MatchedType); break;
            case ITypePatternOperation t: Class(t.MatchedType); break;
            default: No(p.Syntax, "pattern"); break;
        }
        void Class(ITypeSymbol matched)
        {
            if (Untestable(p.InputType, matched) is { } no) No(p.Syntax, "is of " + no);
        }
    }

    void ForEach(IForEachLoopOperation l)
    {
        if (l.Syntax is not ForEachStatementSyntax s) return; // of tuples, said above
        var over = Body.Bare(l.Collection);
        var from = over.Type is IArrayTypeSymbol a ? a.ElementType
            : over.Type?.SpecialType == SpecialType.System_String ? c.Special(SpecialType.System_Char) : null;
        if (from == null) { No(over.Syntax, "foreach over " + over.Type?.Name); return; }
        var to = ((IVariableDeclaratorOperation)l.LoopControlVariable).Symbol.Type;
        if (c.Model(s).GetForEachStatementInfo(s).ElementConversion.IsUserDefined) No(s.Type, "a conversion in foreach");
        else if (to.SpecialType == SpecialType.System_Object) { if (IsFlags(from)) No(s.Type, "boxing of a flags enum"); }
        else if (c.IsScript(from) && !c.IsScript(to)) No(s.Type, "a script as " + to.ToDisplayString());
        else if (!c.IsScript(from) && c.IsScript(to) && from.SpecialType != SpecialType.System_Object || Unchecked(from, to))
            No(s.Type, "a cast of an engine type");
        else ArrayAs(s.Type, from, to);
    }

    void Conversion(IConversionOperation v)
    {
        if (c.FoundScript(v)) return;
        var from = v.Operand.Type;
        var conv = v.GetConversion();
        bool toObject = v.Type.SpecialType == SpecialType.System_Object;
        if (v.IsTryCast)
        {
            if (!toObject && Untestable(from, v.Type) is { } no) No(v.Syntax, "as of " + no);
            return;
        }
        if (conv.IsNullable) { No(v.Syntax, "nullable"); return; }
        if (conv.IsUnboxing && from.SpecialType != SpecialType.System_Object) { No(v.Syntax, "unboxing"); return; }
        // what a concatenation boxes is looked at there
        // and so what a hole of an interpolation or string.Format would
        bool concat = (v.Parent is IBinaryOperation { Type.SpecialType: SpecialType.System_String } or ICompoundAssignmentOperation { Type.SpecialType: SpecialType.System_String }
            or IInterpolationOperation
            || v.Parent is IArgumentOperation { Parent: { } call } && Formats.IsStringFormat(call)
            || v.Parent is IArrayInitializerOperation { Parent.Parent: IArgumentOperation { ArgumentKind: ArgumentKind.ParamArray, Parent: { } many } }
                && Formats.IsStringFormat(many))
            && v.Type.SpecialType == SpecialType.System_Object;
        if (concat || from == null) return;
        if (conv.IsBoxing && !toObject) { No(v.Syntax, "boxing"); return; }
        if (toObject)
        {
            if (IsFlags(from)) No(v.Syntax, "boxing of a flags enum");
            return;
        }
        ArrayAs(v.Syntax, from, v.Type);
        // nothing says what class an engine's number stands for
        if (from is { IsReferenceType: true, SpecialType: not SpecialType.System_Object } && !conv.IsImplicit && c.IsScript(v.Type)
            && !c.IsScript(from)) No(v.Syntax, "a cast of an engine type");
        else if (!conv.IsImplicit && from != null && Unchecked(from, v.Type)) No(v.Syntax, "a cast of an engine type");
        if (!c.IsScript(from) || c.IsScript(v.Type)) return;
        // a script is an UnityEngine.Object only to be compared, and a Component to reach its members
        bool compared = v.Parent is IBinaryOperation { OperatorMethod.ContainingType.Name: "Object" }
            || v.Parent is IConversionOperation { Type.SpecialType: SpecialType.System_Boolean };
        bool receiver = v.Parent is IInvocationOperation i && i.Instance == v || v.Parent is IPropertyReferenceOperation p && p.Instance == v;
        if (!(compared && v.Type.Name == "Object" || receiver || v.OperatorMethod != null))
            No(v.Syntax, "a script as " + v.Type.ToDisplayString());
    }

    void Text(IOperation op) => Value(op, null);

    void Value(IOperation op, string format)
    {
        op = Formats.Unboxed(op);
        if (op.Type != null) Textual(op.Syntax, op.Type, format);
    }

    // Whether a value of type t has a text in that format; Body.ToText makes it.
    void Textual(SyntaxNode at, ITypeSymbol t, string format)
    {
        var st = t.SpecialType;
        var what = t.TypeKind == TypeKind.Enum
                ? t.GetAttributes().Any(a => a.AttributeClass.Name == "FlagsAttribute") ? "text of a flags enum"
                    : format == null ? null : Format(format)
            : Formats.Number(st) ? Formats.Parse(format, st) == null ? Format(format) : null
            : st is SpecialType.System_String or SpecialType.System_Char or SpecialType.System_Boolean || c.TextMethod(t) != null
                ? format == null ? null : Format(format)
            : st == SpecialType.System_Double ? null // said above
            : st == SpecialType.System_Object ? format == null ? null : Format(format)
            : Types.IsPlayer(t) ? "text of a player"
            : "boxing";
        if (what != null) No(at, what);
        static string Format(string f) => "format \"" + f + "\"";
    }

    void StringFormat(IInvocationOperation i)
    {
        if (i.TargetMethod.Parameters[0].Type.SpecialType != SpecialType.System_String) { No(i.Syntax, "string.Format with a culture"); return; }
        if (!Constant(i.Arguments[0].Value, out var format)) return;
        var values = Formats.Arguments(i);
        if (values == null) { No(i.Syntax, "an array for string.Format"); return; }
        var pieces = Formats.Split(format);
        if (pieces == null) { No(i.Arguments[0].Value.Syntax, "format \"" + format + "\""); return; }
        var used = new bool[values.Count];
        foreach (var p in pieces.Where(p => p.Text == null))
            if (p.Index >= values.Count) No(i.Arguments[0].Value.Syntax, $"format item {{{p.Index}}} without an argument");
            else { used[p.Index] = true; Value(values[p.Index], p.Format); }
        for (int k = 0; k < values.Count; k++)
            if (!used[k]) Value(values[k], null);
    }

    // A format is read at compile time.
    bool Constant(IOperation format, out string s)
    {
        s = format.ConstantValue.HasValue ? format.ConstantValue.Value as string : null;
        if (!format.ConstantValue.HasValue) No(format.Syntax, "format that is not constant");
        return format.ConstantValue.HasValue;
    }

    void Invocation(IInvocationOperation i)
    {
        var s = i.TargetMethod;
        for (int k = 0; k < i.Arguments.Length; k++)
            if (i.Arguments[k].Parameter.Ordinal != k) { No(i.Syntax, "named arguments out of order"); break; }
        if (s.Name == "GetComponent" && c.LayerOf(s) == Layer.Extern)
        {
            var of = Compiler.Sought(i);
            if (of == null) No(i.Syntax, "GetComponent of a type that is no typeof");
            else if (!c.IsScript(of) && c.KindMask(of) == 0 && !Compiler.IsTransform(of)) No(i.Syntax, "GetComponent of an engine type");
            else if (!s.IsGenericMethod && c.IsScript(of) && !(i.Parent is IConversionOperation p && c.FoundScript(p)))
                No(i.Syntax, "GetComponent(typeof) of a script without a cast to it");
            return;
        }
        if (s.MethodKind == MethodKind.Constructor) return; // of the base class
        if (s.ContainingType is { Name: "Object", ContainingNamespace.Name: "UnityEngine" } && s.Name is "Equals" or "GetHashCode") { No(i.Syntax, "Object." + s.Name); return; }
        // Transform has it so that `foreach` over one binds
        if (s.Name == "GetEnumerator" && s.ContainingType.Name == "Transform") { No(i.Syntax, "Transform.GetEnumerator"); return; }
        if (c.LayerOf(s) != null) return;
        if (i.Arguments.Any(a => a.Parameter.RefKind is RefKind.Ref or RefKind.Out)) { No(i.Syntax, "ref or out to the host"); return; }
        var type = s.ContainingType.SpecialType;
        if (s.Name == "ToString" && i.Instance?.Type is { } t && (s.Parameters.Length == 0
            || s.Parameters.Length == 1 && s.Parameters[0].Type.SpecialType == SpecialType.System_String))
        {
            string format = null;
            if (s.Parameters.Length == 1 && !Constant(i.Arguments[0].Value, out format)) return;
            if (t.TypeKind != TypeKind.Enum && t.SpecialType == SpecialType.None)
                No(i.Syntax, "ToString of " + t.ToDisplayString());
            else Textual(i.Syntax, t, format);
            return;
        }
        if (type == SpecialType.System_String && s.Name == "Format") { StringFormat(i); return; }
        if (type == SpecialType.System_String && s.Name == "Equals"
            && s.Parameters.All(p => p.Type.SpecialType == SpecialType.System_String)) return;
        if (s.ContainingType.ToDisplayString() == "System.Convert" && s.Name is "ToBase64String" or "FromBase64String"
            && (s.Parameters.Length == 1
                || i.Arguments.Length == 2 && s.Parameters[1].Type.Name == "Base64FormattingOptions"
                    && i.Arguments[1].Value.ConstantValue is { HasValue: true, Value: 0 })) return; // without line breaks
        if (s.ContainingType.ToDisplayString() == "System.Math") return; // double, found above
        if (c.Member(s) != null) return;
        if (Compiler.ArrayCopy(s))
        {
            var arrays = i.Arguments.Where(a => a.Parameter.Type.SpecialType == SpecialType.System_Array).Select(a => a.Value)
                .Prepend(i.Instance).Where(a => a != null).Select(Compiler.CopiedArray).ToArray();
            if (arrays[0] == null || !SymbolEqualityComparer.Default.Equals(arrays[0], arrays[1]))
                No(i.Syntax, $"System.Array.{s.Name} between arrays of different types");
            return;
        }
        if (Compiler.ArraySearch(s))
        {
            if (Bad(s.TypeArguments[0]) != null || !c.Searchable(s.TypeArguments[0]))
                No(i.Syntax, "System.Array.IndexOf in an array of " + s.TypeArguments[0].ToDisplayString());
            return;
        }
        No(i.Syntax, s.ContainingType.ToDisplayString() + "." + s.Name);
    }
}
