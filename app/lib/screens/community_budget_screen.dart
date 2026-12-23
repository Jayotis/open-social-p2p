import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../communities.dart';
import '../format.dart';
import '../theme.dart';
import '../widgets/community_check.dart';
import '../widgets/sky_bar.dart';

/// The community budget (Doc 44, R3): her one limit for all communities,
/// and what each takes of it. Opened from Your node. A change applies at
/// once on the node and is saved there.
///
/// Two kinds of figure, never mixed: what's counted against the budget,
/// which the node's accounting charges, and what's free on the disk, which
/// the node measures. No counted figure is ever called disk use.
class CommunityBudgetScreen extends StatefulWidget {
  const CommunityBudgetScreen({super.key, required this.communities});

  final Communities communities;

  @override
  State<CommunityBudgetScreen> createState() => _CommunityBudgetScreenState();
}

class _CommunityBudgetScreenState extends State<CommunityBudgetScreen> {
  bool _waiting = false;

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

  /// Asks for a new budget and, if it's lower, says what lowering does
  /// before anything is sent.
  Future<void> _setBudget(CommunityBudget b) async {
    final gb = await showDialog<int>(
      context: context,
      builder: (_) => _BudgetDialog(currentGb: b.budgetMb ~/ mbInGb),
    );
    if (gb == null || !mounted) return;
    final megabytes = gb * mbInGb;
    if (megabytes < b.budgetMb) {
      final yes = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text('Lower the budget to $gb GB?'),
          content: const Text(loweringWords),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            TextButton(
              onPressed: () => Navigator.pop(context, true),
              child: const Text('Lower it'),
            ),
          ],
        ),
      );
      if (yes != true) return;
    }
    await _change(() => widget.communities.setBudget(megabytes));
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.communities;
    return Scaffold(
      appBar: SkyBar(AppBar(title: const Text('Community budget'))),
      body: KeepCurrent(
        communities: c,
        child: ListenableBuilder(
          listenable: c,
          builder: (context, _) {
            final b = c.budget;
            if (b == null) {
              return Padding(
                padding: const EdgeInsets.all(Space.m),
                child: Text(c.stale ? cantReachNode : 'Asking your node…'),
              );
            }
            return _body(context, c, b);
          },
        ),
      ),
    );
  }

  Widget _body(BuildContext context, Communities c, CommunityBudget b) {
    final theme = Theme.of(context);
    final can = c.reachable && !_waiting;
    final subs = c.subscriptions ?? const <CommunitySubscription>[];
    final free = b.diskFreeBytes;
    return ListView(
      padding: const EdgeInsets.symmetric(vertical: Space.s),
      children: [
        if (c.old)
          ListTile(
            leading: const Icon(Icons.cloud_off),
            title: Text(lastReadWords(c)),
          ),
        const Padding(
          padding: EdgeInsets.all(Space.m),
          child: Text(
            "Your node keeps communities' posts and media within one "
            'budget, shared between the communities you subscribe to.',
          ),
        ),
        ListTile(
          title: Text('Budget: ${formatBytes(b.budgetBytes)}'),
          subtitle: Text(
            _waiting
                ? 'Waiting for your node…'
                : 'A change applies at once and your node keeps it.',
          ),
          trailing: const Icon(Icons.edit),
          enabled: can,
          onTap: () => _setBudget(b),
        ),
        ListTile(
          title: Text(
            '${formatBytes(b.countedBytes)} counted against your budget',
          ),
          subtitle: const Text(
            "What your node charges to communities: their posts and "
            'records, and the media it holds for them. A file kept for two '
            "communities counts for both. Your own posts' files count for "
            'none.',
          ),
        ),
        for (final s in subs)
          ListTile(
            title: Text(s.name),
            subtitle: Text(
              '${formatBytes(s.heldBytes)} of media and '
              '${formatBytes(s.recordsBytes)} of posts and records counted '
              '· ${shareWords(s)}',
            ),
          ),
        const Divider(),
        Padding(
          padding: const EdgeInsets.fromLTRB(Space.m, Space.s, Space.m, 0),
          child: Text('On the disk', style: theme.textTheme.titleMedium),
        ),
        ListTile(
          title: Text(
            free == null
                ? "Your node didn't say how much is free"
                : "${formatBytes(free)} free on your node's disk",
          ),
          subtitle: Text(
            b.underFloor
                ? 'Under 2 GB free: community copies were let go, and '
                      "nothing is fetched until there's space."
                : 'With under 2 GB free, community copies are let go and '
                      'nothing is fetched.',
          ),
        ),
        const Padding(
          padding: EdgeInsets.symmetric(horizontal: Space.m),
          child: Text(
            "What's free isn't the budget less what's counted. A file "
            'counted for two communities is on the disk once, and posts '
            'and records take more of the disk than their counted size.',
          ),
        ),
        const Padding(
          padding: EdgeInsets.all(Space.m),
          child: Text(
            'Files you opened keep their place before automatic copies, up '
            "to half a community's room for media.",
          ),
        ),
      ],
    );
  }
}

class _BudgetDialog extends StatefulWidget {
  const _BudgetDialog({required this.currentGb});

  final int currentGb;

  @override
  State<_BudgetDialog> createState() => _BudgetDialogState();
}

class _BudgetDialogState extends State<_BudgetDialog> {
  late final _text = TextEditingController(text: widget.currentGb.toString());

  int? get _value {
    final v = int.tryParse(_text.text.trim());
    return v != null && v >= 1 ? v : null;
  }

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Community budget'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(
            'The most your node keeps for all your communities together.',
          ),
          TextField(
            controller: _text,
            autofocus: true,
            keyboardType: TextInputType.number,
            inputFormatters: [FilteringTextInputFormatter.digitsOnly],
            decoration: const InputDecoration(suffixText: 'GB'),
            onChanged: (_) => setState(() {}),
            onSubmitted: (_) {
              if (_value != null) Navigator.pop(context, _value);
            },
          ),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        TextButton(
          onPressed: _value == null
              ? null
              : () => Navigator.pop(context, _value),
          child: const Text('Save'),
        ),
      ],
    );
  }
}
