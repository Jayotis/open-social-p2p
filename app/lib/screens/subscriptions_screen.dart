import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../communities.dart';
import '../format.dart';
import '../theme.dart';
import '../widgets/community_check.dart';
import '../widgets/sky_bar.dart';
import 'community_budget_screen.dart';
import 'subscribe_sheet.dart';

/// Her subscriptions (Doc 44, R2): each one's state, what it holds, and
/// anything she should know. Opened from the Front Page. It's never a
/// scoreboard: no ranks, no counts of what was sent, no comparison.
class SubscriptionsScreen extends StatefulWidget {
  const SubscriptionsScreen({
    super.key,
    required this.communities,
    this.onLook,
  });

  final Communities communities;

  /// Shows her a community without subscribing (Doc 46, R7).
  final void Function(BuildContext context, CommunityCode code)? onLook;

  @override
  State<SubscriptionsScreen> createState() => _SubscriptionsScreenState();
}

class _SubscriptionsScreenState extends State<SubscriptionsScreen> {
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
      body: KeepCurrent(communities: c, child: _list(c)),
    );
  }

  Widget _list(Communities c) => ListenableBuilder(
    listenable: c,
    builder: (context, _) {
      final subs = c.subscriptions;
      return ListView(
        padding: const EdgeInsets.symmetric(vertical: Space.s),
        children: [
          if (c.old) _LastRead(c),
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
              subtitle: Text(_summary(c, s)),
              isThreeLine: s.conditions.isNotEmpty,
              trailing: const Icon(Icons.chevron_right),
              onTap: () => Navigator.push(
                context,
                MaterialPageRoute<void>(
                  builder: (_) => SubscriptionScreen(communities: c, id: s.id),
                ),
              ),
            ),
        ],
      );
    },
  );

  /// Asks for a community's code, then shows what subscribing means before
  /// anything is sent. Until communities can be found (stages 6 and 9), a
  /// code is how a subscription starts.
  Future<void> _subscribe() async {
    final code = await showDialog<CommunityCode>(
      context: context,
      builder: (_) => _CodeDialog(widget.communities),
    );
    if (code == null || !mounted) return;
    await Navigator.push(
      context,
      _sheet(widget.communities, code, onLook: widget.onLook),
    );
  }

  /// The state, what it holds, and what she should know, one to a line. A
  /// new one being checked holds nothing yet.
  static String _summary(Communities c, CommunitySubscription s) => [
    stateLine(c, s),
    if (!s.isNew) heldWords(s),
    for (final condition in s.conditions) conditionWords(condition, s),
  ].join('\n');
}

/// The subscribe sheet for [code].
Route<void> _sheet(
  Communities c,
  CommunityCode code, {
  void Function(BuildContext context, CommunityCode code)? onLook,
}) => MaterialPageRoute<void>(
  builder: (context) => SubscribeSheet(
    communities: c,
    code: code,
    onLook: onLook == null ? null : (code) => onLook(context, code),
    openBudget: () => Navigator.push(
      context,
      MaterialPageRoute<void>(
        builder: (_) => CommunityBudgetScreen(communities: c),
      ),
    ),
  ),
);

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

  /// Asks her first. With [code], a node's whole code under what's said, to
  /// copy.
  Future<bool> _confirm({
    required String title,
    required List<String> says,
    required String action,
    String? code,
  }) async {
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        // With large text it doesn't all fit.
        scrollable: true,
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
            if (code != null) SelectableText(code),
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
    final c = widget.communities;
    // One she gave before may be given again: her node then tries it anew.
    final nodes = await askForContact(
      context,
      c,
      s.id,
      says: addContactWords(s),
    );
    if (nodes != null) await _change(() => c.addContacts(s.id, nodes));
  }

  Future<void> _removeContact(CommunitySubscription s, String node) async {
    if (await _confirm(
      title: 'Remove ${nodeName(node)}?',
      says: const [removeContactWords, contactCodeWords],
      code: node,
      action: 'Remove',
    )) {
      await _change(() => widget.communities.removeContact(s.id, node));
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
    return KeepCurrent(
      communities: c,
      child: ListenableBuilder(
        listenable: c,
        builder: (context, _) {
          final s = c.find(widget.id);
          return Scaffold(
            appBar: SkyBar(AppBar(title: Text(s?.name ?? 'Subscription'))),
            body: s == null ? _none(c) : _body(context, c, s),
            bottomNavigationBar: _actions(context, c, s),
          );
        },
      ),
    );
  }

  /// A new subscription still being checked: there's nothing to pause,
  /// limit or leave yet, only a check to add to or cancel. Of one that ended
  /// without subscribing her: to try again.
  Widget? _actions(
    BuildContext context,
    Communities c,
    CommunitySubscription? s,
  ) {
    final check = c.checkOf(widget.id);
    if (s != null) {
      return s.isNew
          ? CheckActions(communities: c, check: check ?? s.check!)
          : null;
    }
    if (check == null) return null;
    return ActionBar(
      actions: [
        FilledButton(
          // The sheet again, with all it says and the same nodes.
          onPressed: () => Navigator.pushReplacement(
            context,
            _sheet(
              c,
              CommunityCode(check.id, [
                for (final contact in check.contacts) contact.code,
              ]),
            ),
          ),
          child: const Text('Subscribe again'),
        ),
      ],
    );
  }

  /// She isn't subscribed: with what came of the check, if one just ended.
  Widget _none(Communities c) {
    final check = c.checkOf(widget.id);
    return ListView(
      key: const ValueKey('none'),
      padding: const EdgeInsets.all(Space.m),
      children: [
        if (check == null)
          const Text("Your node isn't subscribed to this community.")
        else
          OverCheck(check),
      ],
    );
  }

  Widget _beingChecked(Communities c, CommunitySubscription s) => ListView(
    key: const ValueKey('checking'),
    padding: const EdgeInsets.all(Space.m),
    children: [OpenCheck(communities: c, check: c.checkOf(s.id) ?? s.check!)],
  );

  Widget _body(BuildContext context, Communities c, CommunitySubscription s) {
    if (s.isNew) return _beingChecked(c, s);
    final theme = Theme.of(context);
    final can = c.reachable && !_waiting;
    // With no node to pull it from, the notice says how it is.
    final catchUp = s.notReceiving ? null : catchUpWords(s.catchUp);
    // With one node, or none that answers, her contacts aren't left to be
    // looked for under Advanced.
    final upFront =
        s.notReceiving || s.fromOneNode || s.catchUp == CatchUp.unavailable;
    final served = c.servedCheck(s.id);
    return ListView(
      padding: const EdgeInsets.symmetric(vertical: Space.s),
      children: [
        if (c.old) _LastRead(c),
        Padding(
          padding: const EdgeInsets.all(Space.m),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(stateWord(s.state), style: theme.textTheme.titleMedium),
              if (catchUp != null) Text(catchUp),
              if (s.check?.afterPause ?? false) Text(checkingAgainWords(s)),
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
        for (final condition in s.conditions) _notice(context, condition, s),
        // Right under the notice that asks for it.
        if (s.notReceiving) ..._contacts(s, can),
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
        if (upFront && !s.notReceiving) ..._contacts(s, can),
        if (served != null)
          Padding(
            padding: const EdgeInsets.all(Space.m),
            child: ServedCheck(served),
          ),
        ExpansionTile(
          // What comes and goes above it doesn't close it.
          key: const ValueKey('advanced'),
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
            if (!upFront) ..._contacts(s, can),
          ],
        ),
      ],
    );
  }

  /// One thing she should know, with what she can do about it. That nothing
  /// arrives stands out from what's only for her to know.
  Widget _notice(
    BuildContext context,
    CommunityCondition condition,
    CommunitySubscription s,
  ) => ListTile(
    leading: condition.notReceiving
        ? Icon(Icons.warning_amber, color: Theme.of(context).colorScheme.error)
        : const Icon(Icons.info_outline),
    title: Text(conditionWords(condition, s)),
    subtitle: Text(conditionRemedy(condition)),
  );

  /// *Add a contact*, and under it those she gave, each hers to remove.
  List<Widget> _contacts(CommunitySubscription s, bool can) => [
    ListTile(
      leading: const Icon(Icons.add_link),
      title: const Text('Add a contact'),
      subtitle: const Text(
        'A node to reach this community through, by its code.',
      ),
      enabled: can,
      onTap: () => _addContact(s),
    ),
    for (final node in s.contacts)
      ListTile(
        leading: const Icon(Icons.dns_outlined),
        title: Text(nodeName(node)),
        subtitle: const Text('A contact you gave'),
        trailing: IconButton(
          icon: const Icon(Icons.close),
          tooltip: 'Remove ${nodeName(node)}',
          onPressed: can ? () => _removeContact(s, node) : null,
        ),
      ),
  ];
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

/// A community's code, as someone gave it to her. It's read here, so a
/// mistyped one is told of before the sheet.
class _CodeDialog extends StatefulWidget {
  const _CodeDialog(this.communities);

  final Communities communities;

  @override
  State<_CodeDialog> createState() => _CodeDialogState();
}

class _CodeDialogState extends State<_CodeDialog> {
  final _code = TextEditingController();
  String? _wrong;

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
        decoration: InputDecoration(
          labelText: "The community's code",
          errorText: _wrong,
          errorMaxLines: 3,
        ),
        onChanged: (_) {
          if (_wrong != null) setState(() => _wrong = null);
        },
        onSubmitted: (_) => _done(),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        TextButton(onPressed: _done, child: const Text('Next')),
      ],
    );
  }

  Future<void> _done() async {
    final text = _code.text.trim();
    if (text.isEmpty) return;
    try {
      final code = await widget.communities.readCode(text);
      if (mounted) Navigator.pop(context, code);
    } catch (e) {
      if (mounted) setState(() => _wrong = describeError(e));
    }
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
