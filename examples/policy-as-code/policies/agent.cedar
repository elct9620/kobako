// An agent works only within what the user it acts for may reach.
@id("agent-works-in-users-home")
permit (
  principal is Agent,
  action in [Action::"read", Action::"write"],
  resource is File
)
when { resource in context.user.home };

// Notes may be published to the API, and nothing else.
@id("agent-publishes-notes")
permit (
  principal is Agent,
  action == Action::"http",
  resource == Host::"api.example.com"
)
when { context.method == "POST" && context.path like "/v1/notes*" };

// An agent never exceeds its own scopes, whatever the user may do.
@id("agent-scope-ceiling")
forbid (principal is Agent, action, resource)
unless { action in principal.scopes };
