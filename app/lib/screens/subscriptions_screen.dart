import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../communities.dart';
import '../format.dart';
import '../theme.dart';
import '../widgets/sky_bar.dart';
import 'community_budget_screen.dart';
import 'subscribe_sheet.dart';

/// Her subscriptions (Doc 44, R2): each one's state, what it holds, and
/// anything she should know. Opened from the Front Page. It's never a
/// scoreboard: no ranks, no counts of what was sent, no comparison.
class SubscriptionsScreen extends StatefulWidget {
  const SubscriptionsScreen({super.key, required this.communities});

  final Communities communities;

  @override
  State<SubscriptionsScreen> createState() => _SubscriptionsScreenState();
}

class _SubscriptionsScreenState extends State<SubscriptionsScreen> {
  @override
  void initState() {
    super.initState();
    widget.communities.refresh();
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.communities;
    return Scaffold(
      appBar: SkyBar(
        AppBar(
          title: const Text('Subscriptions'),
          actions: [
            IconButton(
              icon: const Icon(Icons.add),
              tooltip: 'Subscribe with a code',
              onPressed: _subscribe,
            ),
          ],
        ),
      ),
      body: ListenableBuilder(
        listenable: c,
        builder: (context, _) {
          final subs = c.subscriptions;
          return ListView(
            padding: const EdgeInsets.symmetric(vertical: Space.s),
            children: [
              if (c.stale) _LastRead(c),
              if (subs == null && !c.stale)
                const Padding(
                  padding: EdgeInsets.all(Space.m),
                  child: Text('Asking your node…'),
                )
              else if (subs != null && subs.isEmpty)
                const Padding(
                  padding: EdgeInsets.all(Space.m),
                  child: Text(
                    "Your node isn't subscribed to any community. It works "
                    'for a community only after you subscribe to it.',
                  ),
                ),
              for (final s in subs ?? const <CommunitySubscription>[])
                ListTile(
                  title: Text(s.name),
                  subtitle: Text(_summary(s)),
                  isThreeLine: s.conditions.isNotEmpty,
                  trailing: const Icon(Icons.chevron_right),
                  onTap: () => Navigator.push(
                    context,
                    MaterialPageRoute<void>(
                      builder: (_) =>
                          SubscriptionScreen(communities: c, id: s.id),
                    ),
                  ),
                ),
            ],
          );
        },
      ),
    );
  }

  /// Asks for a community's code, then shows what subscribing means before
  /// anything is sent. Until communities can be found (stages 6 and 9), a
  /// code is how a subscription starts.
  Future<void> _subscribe() async {
    final code = await showDialog<String>(
      context: context,
      builder: (_) => const _CodeDialog(),
    );
    if (code == null || !mounted) return;
    final c = widget.communities;
    await Navigator.push(
      context,
      MaterialPageRoute<void>(
        builder: (context) => SubscribeSheet(
          communities: c,
          code: code,
          openBudget: () => Navigator.push(
            context,
            MaterialPageRoute<void>(
              builder: (_) => CommunityBudgetScreen(communities: c),
            ),
          ),
        ),
      ),
    );
  }

  /// The state, what it holds, and what she should know, one to a line.
  static String _summary(CommunitySubscription s) => [
    [stateWord(s.state), ?catchUpWords(s.catchUp)].join(' · '),
    heldWords(s),
    for (final c in s.conditions) conditionWords(c),
  ].join('\n');
}

/// One subscription: everything the node says of it, and what she can do.
class SubscriptionScreen extends StatefulWidget {
  const SubscriptionScreen({
    super.key,
    required this.communities,
    required this.id,
  });

  final Communities communities;
  final String id;

  @override
  State<SubscriptionScreen> createState() => _SubscriptionScreenState();
}

class _SubscriptionScreenState extends State<SubscriptionScreen> {
  /// A change was sent and the node hasn't answered yet.
  bool _waiting = false;

  /// Sends one change. Nothing shows as changed before the node answers;
  /// a refusal is shown with its reason.
  Future<void> _change(Future<void> Function() change) async {
    setState(() => _waiting = true);
    try {
      await change();
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('Not changed: ${describeError(e)}')),
        );
      }
    } finally {
      if (mounted) setState(() => _waiting = false);
    }
  }

  Future<bool> _confirm({
    required String title,
    required List<String> says,
    required String action,
  }) async {
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(title),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final (i, line) in says.indexed)
              Padding(
                padding: EdgeInsets.only(top: i == 0 ? 0 : Space.m),
                child: Text(line),
              ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(action),
          ),
        ],
      ),
    );
    return yes ?? false;
  }

  Future<void> _pause(CommunitySubscription s) async {
    if (await _confirm(
      title: 'Pause ${s.name}?',
      says: const [pauseWords],
      action: 'Pause',
    )) {
      await _change(() => widget.communities.pause(s.id));
    }
  }

  /// Asks the node first whether she's a recognized member here, so the
  /// confirmation says what leaving will really do. If the node doesn't
  /// answer, nothing is sent and nothing is kept to send later.
  Future<void> _unsubscribe() async {
    final c = widget.communities;
    setState(() => _waiting = true);
    final answered = await c.refresh();
    if (!mounted) return;
    setState(() => _waiting = false);
    final s = c.find(widget.id);
    if (!answered || s == null) return;
    final yes = await _confirm(
      title: 'Unsubscribe from ${s.name}?',
      says: [unsubscribeWords, if (s.recognizedMember) leavingIsPublicWords],
      action: 'Unsubscribe',
    );
    if (!yes) return;
    await _change(() => c.unsubscribe(s.id));
    if (mounted && c.find(widget.id) == null) Navigator.maybePop(context);
  }

  Future<void> _addContact(CommunitySubscription s) async {
    final code = await showDialog<String>(
      context: context,
      builder: (_) => const _ContactDialog(),
    );
    if (code != null) {
      await _change(() => widget.communities.addContact(s.id, code));
    }
  }

  Future<void> _limit(CommunitySubscription s) async {
    final limit = await showDialog<_Limit>(
      context: context,
      builder: (_) => _LimitDialog(current: s.limitMb),
    );
    if (limit != null) {
      await _change(() => widget.communities.setLimit(s.id, limit.megabytes));
    }
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.communities;
    return ListenableBuilder(
      listenable: c,
      builder: (context, _) {
        final s = c.find(widget.id);
        return Scaffold(
          appBar: SkyBar(AppBar(title: Text(s?.name ?? 'Subscription'))),
          body: s == null
              ? const Padding(
                  padding: EdgeInsets.all(Space.m),
                  child: Text("Your node isn't subscribed to this community."),
                )
              : _body(context, c, s),
        );
      },
    );
  }

  Widget _body(BuildContext context, Communities c, CommunitySubscription s) {
    final theme = Theme.of(context);
    final can = c.reachable && !_waiting;
    final catchUp = catchUpWords(s.catchUp);
    return ListView(
      padding: const EdgeInsets.symmetric(vertical: Space.s),
      children: [
        if (c.stale) _LastRead(c),
        Padding(
          padding: const EdgeInsets.all(Space.m),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(stateWord(s.state), style: theme.textTheme.titleMedium),
              if (catchUp != null) Text(catchUp),
              const SizedBox(height: Space.s),
              Text(heldWords(s)),
              Text(recordsWords(s)),
              Text(shareWords(s)),
              Text(sinceWords(s, c.now)),
              if (_waiting)
                const Padding(
                  padding: EdgeInsets.only(top: Space.s),
                  child: Text('Waiting for your node…'),
                ),
            ],
          ),
        ),
        for (final condition in s.conditions)
          ListTile(
            leading: const Icon(Icons.info_outline),
            title: Text(conditionWords(condition)),
            subtitle: Text(conditionRemedy(condition)),
          ),
        const Divider(),
        if (s.state == SubscriptionState.paused)
          ListTile(
            leading: const Icon(Icons.play_arrow),
            title: const Text('Resume'),
            enabled: can,
            onTap: () => _change(() => c.resume(s.id)),
          )
        else if (s.state == SubscriptionState.active)
          ListTile(
            leading: const Icon(Icons.pause),
            title: const Text('Pause'),
            subtitle: const Text(pauseWords),
            enabled: can,
            onTap: () => _pause(s),
          ),
        ListTile(
          leading: const Icon(Icons.logout),
          title: const Text('Unsubscribe'),
          subtitle: c.reachable
              ? null
              : const Text(
                  '$cantReachNode Unsubscribing waits until it does: '
                  'nothing is kept to send later.',
                ),
          enabled: can,
          onTap: _unsubscribe,
        ),
        if (s.catchUp == CatchUp.unavailable) _contactTile(s, can),
        ExpansionTile(
          title: const Text('Advanced'),
          children: [
            ListTile(
              title: const Text('Limit this community'),
              subtitle: Text(
                s.limitMb == null
                    ? 'No limit of its own. A limit only caps: it never '
                          'raises a share past your budget.'
                    : 'Limited to ${formatBytes(s.limitMb! * 1024 * 1024)}. '
                          'A limit only caps: it never raises a share past '
                          'your budget.',
              ),
              enabled: can,
              onTap: () => _limit(s),
            ),
            if (s.catchUp != CatchUp.unavailable) _contactTile(s, can),
          ],
        ),
      ],
    );
  }

  Widget _contactTile(CommunitySubscription s, bool can) => ListTile(
    leading: const Icon(Icons.add_link),
    title: const Text('Add a contact'),
    subtitle: const Text(
      'A node to reach this community through, by its code.',
    ),
    enabled: can,
    onTap: () => _addContact(s),
  );
}

/// The line over a state that isn't current.
class _LastRead extends StatelessWidget {
  const _LastRead(this.communities);

  final Communities communities;

  @override
  Widget build(BuildContext context) {
    return ListTile(
      leading: const Icon(Icons.cloud_off),
      title: Text(lastReadWords(communities)),
    );
  }
}

/// A community's code, as someone gave it to her.
class _CodeDialog extends StatefulWidget {
  const _CodeDialog();

  @override
  State<_CodeDialog> createState() => _CodeDialogState();
}

class _CodeDialogState extends State<_CodeDialog> {
  final _code = TextEditingController();

  @override
  void dispose() {
    _code.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Subscribe with a code'),
      content: TextField(
        controller: _code,
        autofocus: true,
        decoration: const InputDecoration(labelText: "The community's code"),
        onSubmitted: (v) => _done(context, v),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        TextButton(
          onPressed: () => _done(context, _code.text),
          child: const Text('Next'),
        ),
      ],
    );
  }

  void _done(BuildContext context, String code) {
    if (code.trim().isEmpty) return;
    Navigator.pop(context, code.trim());
  }
}

class _ContactDialog extends StatefulWidget {
  const _ContactDialog();

  @override
  State<_ContactDialog> createState() => _ContactDialogState();
}

class _ContactDialogState extends State<_ContactDialog> {
  final _text = TextEditingController();

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final code = _text.text.trim();
    return AlertDialog(
      title: const Text('Add a contact'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(
            'The code of a node that carries this community. Your node asks '
            'it for the community when nobody else answers.',
          ),
          TextField(
            controller: _text,
            autofocus: true,
            decoration: const InputDecoration(hintText: "A node's code"),
            onChanged: (_) => setState(() {}),
          ),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        TextButton(
          onPressed: code.isEmpty ? null : () => Navigator.pop(context, code),
          child: const Text('Add'),
        ),
      ],
    );
  }
}

/// A limit chosen in the dialog: megabytes, or none.
class _Limit {
  const _Limit(this.megabytes);

  final int? megabytes;
}

class _LimitDialog extends StatefulWidget {
  const _LimitDialog({required this.current});

  final int? current;

  @override
  State<_LimitDialog> createState() => _LimitDialogState();
}

class _LimitDialogState extends State<_LimitDialog> {
  late final _text = TextEditingController(
    text: widget.current?.toString() ?? '',
  );

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final value = int.tryParse(_text.text.trim());
    return AlertDialog(
      title: const Text('Limit this community'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(
            'The most this community may take of your budget. Your node '
            'lets go at once of its copies over the limit, the ones used '
            'least lately first.',
          ),
          TextField(
            controller: _text,
            autofocus: true,
            keyboardType: TextInputType.number,
            inputFormatters: [FilteringTextInputFormatter.digitsOnly],
            decoration: const InputDecoration(suffixText: 'MB'),
            onChanged: (_) => setState(() {}),
          ),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        if (widget.current != null)
          TextButton(
            onPressed: () => Navigator.pop(context, const _Limit(null)),
            child: const Text('No limit'),
          ),
        TextButton(
          onPressed: value == null
              ? null
              : () => Navigator.pop(context, _Limit(value)),
          child: const Text('Save'),
        ),
      ],
    );
  }
}
