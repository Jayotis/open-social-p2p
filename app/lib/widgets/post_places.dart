import 'package:flutter/material.dart';

import '../community_words.dart';
import '../format.dart';
import '../node.dart';
import '../screens/ask_sponsor_screen.dart';
import '../screens/community_thread_screen.dart';
import '../src/rust/api/osp.dart';
import '../theme.dart';
import 'where_to_post.dart';
import 'while_seen.dart';

/// Under her own post, a line for each community it was to go to: where it
/// stands there, and what she can do about it (Doc 46, R4).
class PostPlaces extends StatefulWidget {
  const PostPlaces({super.key, required this.node, required this.post});

  final HomeNode node;
  final Post post;

  @override
  State<PostPlaces> createState() => _PostPlacesState();
}

class _PostPlacesState extends State<PostPlaces> {
  bool _busy = false;

  HomeNode get _node => widget.node;

  /// Does what the line offers, and shows how it stands then.
  Future<void> _act(PostInCommunity p) async {
    final (app, post) = (_node.app, widget.post.id);
    final there =
        p.state == PostInState.unconfirmed || p.state == PostInState.confirmed;
    if (there && !await _sure(p)) return;
    if (!mounted) return;
    if (p.sponsoredBy == null && p.state == PostInState.notThere) {
      return _askAnother(p);
    }
    final messenger = ScaffoldMessenger.of(context);
    void say(String words) =>
        messenger.showSnackBar(SnackBar(content: Text(words)));
    setState(() => _busy = true);
    try {
      Object? refused;
      try {
        await switch (p.state) {
          _ when p.sponsoredBy != null => _postSponsored(p),
          PostInState.waiting when _asking(p) => app.communityAskSponsorBack(
            id: p.id,
            post: post,
          ),
          PostInState.waiting => app.communityDontPlace(id: p.id, post: post),
          PostInState.unconfirmed ||
          PostInState.confirmed => app.communityTakeOut(id: p.id, post: post),
          PostInState.tooFew ||
          PostInState.takenOut => app.communityPlace(id: p.id, post: post),
          PostInState.notThere || PostInState.unknown => Future<void>.value(),
        };
      } catch (e) {
        refused = e;
      }
      final places = await _node.readPlaces(post);
      if (refused == null) return;
      final now = places.where((q) => q.id == p.id).firstOrNull;
      // Her node signed it while she said not to.
      final late =
          p.state == PostInState.waiting &&
          (now?.state == PostInState.unconfirmed ||
              now?.state == PostInState.confirmed);
      // What she asked for is so, and only the answer got lost.
      final done = switch (p.state) {
        PostInState.waiting => now?.state != PostInState.waiting,
        PostInState.unconfirmed ||
        PostInState.confirmed => now?.state == PostInState.takenOut,
        _ => now != null && now.state != p.state,
      };
      if (late) {
        say(tooLateWords(p.name));
      } else if (!done) {
        say(describeError(refused));
      }
    } catch (e) {
      say("Couldn't reach your node: ${describeError(e)}");
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// She asked somebody to sponsor it, and that's open.
  static bool _asking(PostInCommunity p) =>
      p.ask?.state == SponsorAskState.asked ||
      p.ask?.state == SponsorAskState.onItsWay;

  /// Somebody sponsored it, and she says that it goes there.
  Future<void> _postSponsored(PostInCommunity p) async {
    if (!await toldWhatGoesTo(context, _node, p.id, widget.post.id)) return;
    await _node.app.communityPlace(id: p.id, post: widget.post.id);
  }

  /// The one she asked didn't take it on: she can ask somebody else.
  Future<void> _askAnother(PostInCommunity p) async {
    final messenger = ScaffoldMessenger.of(context);
    final ask = await askSponsor(
      context,
      _node,
      community: p.id,
      name: p.name,
      post: widget.post,
    );
    if (ask == null) return;
    messenger.showSnackBar(SnackBar(content: Text(askedNowWords(ask, p.name))));
    await _follow();
  }

  Future<bool> _sure(PostInCommunity p) async =>
      await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text('Take your post out of ${p.name}?'),
          content: Text(takeOutWords(p.name)),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const Text('Take it out'),
            ),
          ],
        ),
      ) ??
      false;

  /// A post on its way gets there by itself: its line follows.
  Future<void> _follow() async {
    if (_busy || _node.reachability != Reachability.online) return;
    try {
      await _node.readPlaces(widget.post.id);
    } catch (e) {
      debugPrint("Couldn't ask where a post stands: $e");
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _node,
    builder: (context, _) {
      final places = _node.placesOf(widget.post);
      if (places.isEmpty) return const SizedBox.shrink();
      final lines = Padding(
        padding: const EdgeInsets.fromLTRB(Space.m, 0, Space.xs, Space.xs),
        child: Column(children: [for (final p in places) _line(context, p)]),
      );
      return places.any((p) => p.state == PostInState.waiting)
          ? WhileSeen(read: _follow, child: lines)
          : lines;
    },
  );

  Widget _line(BuildContext context, PostInCommunity p) {
    final scheme = Theme.of(context).colorScheme;
    final online = _node.reachability == Reachability.online;
    return Row(
      children: [
        Icon(Icons.groups_outlined, size: 18, color: scheme.onSurfaceVariant),
        const SizedBox(width: Space.s),
        Expanded(
          child: InkWell(
            // Once it was there, its thread is.
            onTap:
                p.state == PostInState.waiting ||
                    p.state == PostInState.notThere
                ? null
                : () => openCommunityThread(
                    context,
                    _node,
                    community: p.id,
                    communityName: p.name,
                    post: widget.post.id,
                  ),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: Space.s),
              child: Text(
                placeWords(p),
                style: Theme.of(
                  context,
                ).textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
              ),
            ),
          ),
        ),
        if (placeActionWords(p) case final action?)
          PopupMenuButton<void>(
            tooltip: 'Your post in ${p.name}',
            enabled: online && !_busy,
            icon: const Icon(Icons.more_vert, size: 20),
            itemBuilder: (_) => [
              PopupMenuItem(onTap: () => _act(p), child: Text(action)),
            ],
          ),
      ],
    );
  }
}
