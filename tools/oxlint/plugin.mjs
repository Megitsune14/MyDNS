const reportNode = (message, ...types) => ({
  meta: { type: "suggestion", schema: [] },
  create: (context) =>
    Object.fromEntries(types.map((type) => [type, (node) => context.report({ node, message })])),
});

const isMethodValue = ({ parent }) =>
  parent.type === "MethodDefinition" ||
  (parent.type === "Property" && (parent.method || parent.kind !== "init"));

const noComments = {
  meta: { type: "suggestion", schema: [] },
  create: (context) => ({
    Program: () => {
      for (const comment of context.sourceCode.getAllComments()) {
        if (comment.type === "Shebang") continue;
        context.report({ loc: comment.loc, message: "Comments are not allowed." });
      }
    },
  }),
};

const arrowFunctionsOnly = {
  meta: { type: "suggestion", schema: [] },
  create: (context) => {
    const report = (node) => context.report({ node, message: "Use an arrow function." });
    return {
      FunctionDeclaration: report,
      FunctionExpression: (node) => {
        if (!isMethodValue(node)) report(node);
      },
    };
  },
};

export default {
  meta: { name: "mydns" },
  rules: {
    "no-comments": noComments,
    "no-switch": reportNode(
      "Use a lookup object or if statements instead of switch.",
      "SwitchStatement",
    ),
    "arrow-functions-only": arrowFunctionsOnly,
  },
};
