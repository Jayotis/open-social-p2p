import 'package:flutter/material.dart';

import '../community_words.dart';
import '../format.dart';
import '../node.dart';
import '../src/rust/api/osp.dart';
import '../theme.dart';

/// Lets her pick a community for a new post, or for her [post] that's out
/// (Doc 46, R4). Each says what she can do there, and one she can't post in
/// can't be picked, but for one where [post] needs a sponsor: somebody can
/// be asked. Before the first post in a community she reads what goes along,
/// and picks it or doesn't. Null if she picked none.
Future<CommunityDestination?> pickCommunity(
  BuildContext context,
  HomeNode node, {
  String? post,
  Set<String> not = const {},
}) async {
  final picked = await showModalBottomSheet<CommunityDestination>(
    context: context,
    isScrollControlled: true,
    showDragHandle: true,
    builder: (context) => _Communities(node: node, post: post, not: not),
  );
  if (picked == null || !context.mounted) return null;
  return await _toldWhatGoes(context, picked) ? picked : null;
}

/// Before her [post] goes to a community that somebody sponsored it in: she
/// reads what goes along, if it doesn't yet. Whether she goes on. If she
/// couldn't be asked, as she left the page meanwhile, she doesn't.
Future<bool> toldWhatGoesTo(
  BuildContext context,
  HomeNode node,
  String community,
  String post,
) async {
  final to = (await node.app.communityDestinations(
    post: post,
  )).where((d) => d.id == community).firstOrNull;
  if (to == null) return false;
  if (_goesAlready(to)) return true;
  return context.mounted && await _toldWhatGoes(context, to);
}

/// Her profile goes to that community's nodes with something of hers there.
bool _goesAlready(CommunityDestination to) =>
    to.profile == CommunityShowsProfile.yes ||
    to.profile == CommunityShowsProfile.posted;

/// Her profile goes along with a post. Where it doesn't go yet, she reads
/// what it holds first. Whether she goes on.
Future<bool> _toldWhatGoes(
  BuildContext context,
  CommunityDestination to,
) async {
  if (_goesAlready(to)) return true;
  return await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          scrollable: true,
          title: Text('Post in ${to.name}?'),
          content: const Text(profileGoesWords),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const Text('Add it'),
            ),
          ],
        ),
      ) ??
      false;
}

/// For *New post* on a community's page: that community, if she can post
/// there and goes on after reading what goes along. Otherwise she's told why
/// not, and it's null.
Future<CommunityDestination?> pickThis(
  BuildContext context,
  HomeNode node,
  String community,
) async {
  final messenger = ScaffoldMessenger.of(context);
  final CommunityDestination? to;
  try {
    to = (await node.app.communityDestinations())
        .where((d) => d.id == community)
        .firstOrNull;
  } catch (e) {
    messenger.showSnackBar(
      SnackBar(content: Text("Couldn't ask your node: ${describeError(e)}")),
    );
    return null;
  }
  if (to == null) {
    messenger.showSnackBar(
      const SnackBar(
        content: Text('Your node is still checking this community.'),
      ),
    );
    return null;
  }
  if (!context.mounted) return null;
  if (!canAdd(to.may)) {
    messenger.showSnackBar(SnackBar(content: Text('${mayPostWords(to.may)}.')));
    return null;
  }
  return await _toldWhatGoes(context, to) ? to : null;
}

class _Communities extends StatefulWidget {
  const _Communities({
    required this.node,
    required this.post,
    required this.not,
  });

  final HomeNode node;
  final String? post;

  /// Those picked already.
  final Set<String> not;

  @override
  State<_Communities> createState() => _CommunitiesState();
}

class _CommunitiesState extends State<_Communities> {
  List<CommunityDestination>? _all;
  String? _error;

  bool _mayPick(CommunityDestination to) =>
      canAdd(to.may) ||
      widget.post != null && to.may == CommunityMayPost.needsSponsor;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final all = await widget.node.app.communityDestinations(
        post: widget.post,
      );
      // Where she can post comes first.
      all.sort((a, b) {
        int rank(CommunityDestination d) => canAdd(d.may)
            ? 0
            : _mayPick(d)
            ? 1
            : 2;
        final by = rank(a).compareTo(rank(b));
        return by != 0
            ? by
            : a.name.toLowerCase().compareTo(b.name.toLowerCase());
      });
      if (mounted) setState(() => _all = all);
    } catch (e) {
      if (mounted) setState(() => _error = describeError(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final all = _all;
    final error = _error;
    return SafeArea(
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxHeight: MediaQuery.sizeOf(context).height * 0.7,
        ),
        child: ListView(
          shrinkWrap: true,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(Space.m, 0, Space.m, Space.s),
              child: Text(
                'Post in a community',
                style: Theme.of(context).textTheme.titleMedium,
              ),
            ),
            if (error != null)
              Padding(
                padding: const EdgeInsets.all(Space.m),
                child: Text("Couldn't ask your node: $error"),
              )
            else if (all == null)
              const Padding(
                padding: EdgeInsets.all(Space.l),
                child: Center(child: CircularProgressIndicator()),
              )
            else if (all.isEmpty)
              const Padding(
                padding: EdgeInsets.all(Space.m),
                child: Text("You don't subscribe to a community yet."),
              )
            else
              for (final to in all)
                ListTile(
                  enabled: _mayPick(to) && !widget.not.contains(to.id),
                  leading: const Icon(Icons.groups_outlined),
                  title: Text(to.name),
                  subtitle: Text(
                    widget.not.contains(to.id)
                        ? 'Added'
                        : mayPostWords(to.may, out: widget.post != null),
                  ),
                  onTap: () => Navigator.pop(context, to),
                ),
          ],
        ),
      ),
    );
  }
}

/// The composer's row: where the post goes, with the communities she added.
class WhereRow extends StatelessWidget {
  const WhereRow({
    super.key,
    required this.communities,
    required this.onAdd,
    required this.onRemove,
  });

  /// Their names by their codes.
  final Map<String, String> communities;

  /// Null once the post is on its way.
  final VoidCallback? onAdd;
  final void Function(String id)? onRemove;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('Where', style: text.labelLarge),
        Wrap(
          spacing: Space.s,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            const Chip(
              avatar: Icon(Icons.person_outline, size: 18),
              label: Text('Your profile'),
            ),
            for (final MapEntry(key: id, value: name) in communities.entries)
              // Not one that's greyed out while the post is sent: it goes there.
              Chip(
                avatar: const Icon(Icons.groups_outlined, size: 18),
                label: Text(name),
                deleteButtonTooltipMessage: 'Not in $name',
                onDeleted: onRemove == null ? null : () => onRemove!(id),
              ),
            ActionChip(
              avatar: const Icon(Icons.add, size: 18),
              label: const Text('Add a community'),
              tooltip: 'Post in a community too',
              onPressed: onAdd,
            ),
          ],
        ),
        if (communities.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: Space.xs),
            child: Text(alsoOnProfileWords, style: text.bodySmall),
          ),
      ],
    );
  }
}
