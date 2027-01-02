import 'package:flutter/material.dart';

import '../blocking.dart';
import '../community_words.dart';
import '../format.dart';
import '../node.dart';
import '../osp_codes.dart';
import '../report.dart';
import '../screens/ask_sponsor_screen.dart';
import '../screens/image_screen.dart';
import '../screens/player_screen.dart';
import '../screens/profile_screen.dart';
import '../screens/thread_screen.dart';
import '../src/rust/api/osp.dart';
import '../theme.dart';
import 'delete_bar.dart';
import 'like_button.dart';
import 'person_avatar.dart';
import 'post_action.dart';
import 'post_places.dart';
import 'where_to_post.dart';

/// One post in the feed: author, text, photos and videos, and reshare.
class PostCard extends StatelessWidget {
  const PostCard({super.key, required this.node, required this.post});

  final HomeNode node;
  final Post post;

  Future<void> _reshare(BuildContext context) async {
    final host = await showModalBottomSheet<bool>(
      context: context,
      builder: (context) => SafeArea(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            ListTile(
              leading: const Icon(Icons.repeat),
              title: const Text('Reshare'),
              onTap: () => Navigator.pop(context, false),
            ),
            if (post.media.isNotEmpty)
              ListTile(
                leading: const Icon(Icons.cloud_upload_outlined),
                title: const Text('Share, and help keep it available'),
                subtitle: const Text(
                  'Your node keeps a copy of the photos and videos and passes '
                  "it on, so they stay available when the author's node is "
                  'off. This uses your home upload bandwidth.',
                ),
                onTap: () => Navigator.pop(context, true),
              ),
          ],
        ),
      ),
    );
    if (host == null || !context.mounted) return;
    final messenger = ScaffoldMessenger.of(context);
    try {
      await node.app.reshare(postId: post.id, host: host);
      messenger.showSnackBar(
        SnackBar(
          content: Text(host ? 'Reshared, and hosting a copy.' : 'Reshared.'),
        ),
      );
      await node.refresh();
    } catch (e) {
      messenger.showSnackBar(
        SnackBar(content: Text("Couldn't reshare: ${describeError(e)}")),
      );
    }
  }

  /// Her post goes to a community as well: its line under it says how it
  /// stands there.
  Future<void> _postIn(BuildContext context) async {
    final messenger = ScaffoldMessenger.of(context);
    final to = await pickCommunity(context, node, post: post.id);
    if (to == null) return;
    if (to.may == CommunityMayPost.needsSponsor) {
      if (!context.mounted) return;
      final ask = await askSponsor(
        context,
        node,
        community: to.id,
        name: to.name,
        post: post,
      );
      // Without one she may have gone back while it was on its way.
      if (ask != null) {
        messenger.showSnackBar(
          SnackBar(content: Text(askedNowWords(ask, to.name))),
        );
      }
    } else {
      try {
        await node.app.communityPlace(id: to.id, post: post.id);
      } catch (e) {
        messenger.showSnackBar(
          SnackBar(
            content: Text(
              "Couldn't post it in ${to.name}: ${describeError(e)}",
            ),
          ),
        );
        return;
      }
    }
    try {
      await node.readPlaces(post.id);
    } catch (e) {
      // It's asked for. The next look at her posts says how it stands.
      debugPrint("Couldn't ask where a post stands: $e");
    }
  }

  /// Deletes the owner's post or reshare [id] after a minute, with an undo
  /// meanwhile, saying first what deleting does (ADR 0019).
  Future<void> _delete(BuildContext context, String id) async {
    final reshare = id != post.id;
    final what = reshare ? 'your reshare' : 'your post';
    final sure = await showModalBottomSheet<bool>(
      context: context,
      // With large letters, and a post in communities, it's a long text.
      isScrollControlled: true,
      builder: (context) => SafeArea(
        child: SingleChildScrollView(
          child: ListTile(
            leading: const Icon(Icons.delete_outline),
            title: Text('Delete $what'),
            subtitle: Text(
              reshare
                  ? 'It goes from the feeds of those who follow you, and '
                        "your node stops hosting the post's media."
                  : [
                      'Nodes running this software drop it, and its photos '
                          'and videos, as they hear: within minutes for '
                          'those online. Copies people saved stay. It '
                          "can't be undone once sent.",
                      ?deleteTakesOutWords(node.placesOf(post)),
                    ].join(' '),
            ),
            onTap: () => Navigator.pop(context, true),
          ),
        ),
      ),
    );
    if (sure != true || !context.mounted) return;
    deleteWithUndo(
      ScaffoldMessenger.of(context),
      node,
      id,
      text: 'Deleting $what in a minute.',
    );
  }

  void _openProfile(BuildContext context) => Navigator.of(context).push(
    MaterialPageRoute(
      builder: (_) => ProfileScreen(
        node: node,
        identity: post.authorIdentity,
        name: post.author,
      ),
    ),
  );

  void _openThread(BuildContext context) => Navigator.of(context).push(
    MaterialPageRoute(
      builder: (_) => ThreadScreen(node: node, post: post),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final quiet = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final published = DateTime.tryParse(post.published);
    final online = node.reachability == Reachability.online;
    final resharers = post.resharers ?? 0;
    // The owner's reshare: tapping again offers to take it back. While its
    // delete waits out the minute, it's as good as gone.
    final mine = switch (post.reshared) {
      final id? when !node.isDeleting(id) => id,
      _ => null,
    };
    return Card(
      margin: const EdgeInsets.fromLTRB(Space.m, Space.s, Space.m, 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (post.resharedBy != null)
            Padding(
              padding: const EdgeInsets.fromLTRB(Space.m, Space.m, Space.m, 0),
              child: Row(
                children: [
                  Icon(Icons.repeat, size: 16, color: quiet?.color),
                  const SizedBox(width: Space.s),
                  Expanded(
                    child: Text(
                      'Reshared by ${post.resharedBy}${post.resharerHosts ? ', who hosts a copy' : ''}',
                      style: quiet,
                    ),
                  ),
                ],
              ),
            ),
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.m, Space.s, Space.xs, 0),
            child: Row(
              children: [
                Expanded(
                  child: InkWell(
                    borderRadius: BorderRadius.circular(Corner.s),
                    onTap: () => _openProfile(context),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(vertical: Space.s),
                      child: Row(
                        children: [
                          PersonAvatar(
                            node: node,
                            name: post.author,
                            identity: post.authorIdentity,
                            picture: post.authorPicture,
                            radius: 18,
                          ),
                          const SizedBox(width: Space.s + 4),
                          Flexible(
                            child: Text(
                              post.author.isEmpty ? 'Someone' : post.author,
                              style: theme.textTheme.titleSmall,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                            ),
                          ),
                          if (published != null) ...[
                            Text('  ·  ', style: quiet),
                            Text(formatAgo(published), style: quiet),
                          ],
                        ],
                      ),
                    ),
                  ),
                ),
                PopupMenuButton<String>(
                  tooltip: 'More',
                  icon: Icon(Icons.more_horiz, color: quiet?.color),
                  onSelected: (choice) => switch (choice) {
                    'delete' => _delete(context, post.deletable!),
                    'place' => _postIn(context),
                    'report' => openReport(reportUri(post: post.id)),
                    'hide' => blockPost(context, node, post.id),
                    'block' => blockPerson(
                      context,
                      node,
                      identity: post.authorIdentity,
                      name: post.author,
                    ),
                    _ => sharePost(context, node, post),
                  },
                  itemBuilder: (_) => [
                    PopupMenuItem(
                      value: 'share',
                      enabled: online,
                      child: const ListTile(
                        leading: Icon(Icons.share),
                        title: Text('Share'),
                        contentPadding: EdgeInsets.zero,
                      ),
                    ),
                    if (node.frontPage &&
                        post.authorIdentity == node.paired?.identity)
                      PopupMenuItem(
                        value: 'place',
                        enabled: online,
                        child: const ListTile(
                          leading: Icon(Icons.groups_outlined),
                          title: Text('Post in a community'),
                          contentPadding: EdgeInsets.zero,
                        ),
                      ),
                    if (post.deletable != null)
                      PopupMenuItem(
                        value: 'delete',
                        enabled: online,
                        child: const ListTile(
                          leading: Icon(Icons.delete_outline),
                          title: Text('Delete'),
                          contentPadding: EdgeInsets.zero,
                        ),
                      ),
                    if (post.authorIdentity != node.paired?.identity) ...[
                      PopupMenuItem(
                        value: 'hide',
                        enabled: online,
                        child: const ListTile(
                          leading: Icon(Icons.visibility_off_outlined),
                          title: Text('Hide this post'),
                          contentPadding: EdgeInsets.zero,
                        ),
                      ),
                      PopupMenuItem(
                        value: 'block',
                        enabled: online,
                        child: ListTile(
                          leading: const Icon(Icons.block),
                          title: Text('Block ${shownAuthor(post.author)}'),
                          contentPadding: EdgeInsets.zero,
                        ),
                      ),
                    ],
                    // Not through the node, so it works with the node down.
                    if (post.authorIdentity != node.paired?.identity)
                      const PopupMenuItem(
                        value: 'report',
                        child: ListTile(
                          leading: Icon(Icons.flag_outlined),
                          title: Text('Report'),
                          contentPadding: EdgeInsets.zero,
                        ),
                      ),
                  ],
                ),
              ],
            ),
          ),
          if (post.foundThrough != null)
            Padding(
              padding: const EdgeInsets.fromLTRB(Space.m, 0, Space.m, Space.s),
              child: Text(listedBy(post.foundThrough!), style: quiet),
            ),
          if (post.text.isNotEmpty)
            Padding(
              padding: const EdgeInsets.fromLTRB(Space.m, 0, Space.m, Space.s),
              // Selectable, but read as text, not as a text field.
              child: SelectionArea(
                child: Text(post.text, style: theme.textTheme.bodyLarge),
              ),
            ),
          for (final media in post.media)
            MediaTile(node: node, post: post, media: media),
          // With the Front Page switched off nothing of communities shows.
          if (node.frontPage && post.authorIdentity == node.paired?.identity)
            PostPlaces(node: node, post: post),
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.xs, 0, Space.xs, Space.xs),
            child: Row(
              children: [
                LikeButton(node: node, post: post, compact: true),
                PostAction(
                  icon: Icons.chat_bubble_outline,
                  label: 'Replies',
                  onPressed: online ? () => _openThread(context) : null,
                ),
                PostAction(
                  icon: Icons.repeat,
                  label: [
                    mine == null ? 'Reshare' : 'You reshared this',
                    if (resharers == 1) 'Reshared by 1 person',
                    if (resharers > 1) 'Reshared by $resharers people',
                  ].join('. '),
                  count: resharers,
                  color: mine == null ? null : theme.colorScheme.primary,
                  onPressed: !online
                      ? null
                      : mine == null
                      ? () => _reshare(context)
                      : () => _delete(context, mine),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// A photo, or a video's still, as large as the screen is wide. It opens
/// whole. Shown, it's fetched by the node if it isn't there yet.
class MediaTile extends StatelessWidget {
  const MediaTile({
    super.key,
    required this.node,
    required this.post,
    required this.media,
    this.community,
  });

  final HomeNode node;
  final Post post;
  final Media media;

  /// The community the post is shown in, whose nodes its files come from.
  final String? community;

  void _open(BuildContext context) {
    final screen = media.isVideo
        ? PlayerScreen(
            node: node,
            post: post,
            media: media,
            community: community,
          )
        : ImageScreen(node: node, media: media, community: community);
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => screen));
  }

  @override
  Widget build(BuildContext context) {
    final aspect = media.width > 0 && media.height > 0
        ? media.width / media.height
        : 16 / 9;
    // Tall portrait media gets a shorter box in the feed; it opens in full.
    final box = aspect < 0.8 ? 0.8 : aspect;
    final thumb = media.thumbnailBlob;
    final scheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.fromLTRB(Space.m, Space.xs, Space.m, Space.xs),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(Corner.s + 4),
        child: AspectRatio(
          aspectRatio: box,
          child: InkWell(
            onTap: () => _open(context),
            child: Stack(
              fit: StackFit.expand,
              children: [
                ColoredBox(color: scheme.surfaceContainerHighest),
                Center(
                  child: Icon(
                    media.isVideo ? Icons.movie_outlined : Icons.image_outlined,
                    size: 40,
                    color: scheme.outline,
                  ),
                ),
                if (thumb != null)
                  FutureBuilder<String>(
                    future: node.mediaUrl(
                      thumb,
                      'image/webp',
                      community: community,
                    ),
                    builder: (context, url) => url.hasData
                        ? Image.network(
                            url.data!,
                            fit: BoxFit.cover,
                            errorBuilder: (_, _, _) => const Center(
                              child: Icon(Icons.broken_image_outlined),
                            ),
                          )
                        : const SizedBox.shrink(),
                  ),
                if (media.isVideo)
                  Center(
                    child: CircleAvatar(
                      radius: 28,
                      backgroundColor: Palette.night.withValues(alpha: 0.6),
                      child: const Icon(
                        Icons.play_arrow,
                        color: Palette.moon,
                        size: 36,
                      ),
                    ),
                  ),
                Positioned(
                  right: 8,
                  bottom: 8,
                  child: _Badge(
                    text: [
                      if (media.durationMs != null)
                        formatDuration(media.durationMs!),
                      formatBytes(media.size),
                      if (!media.onNode) 'not on your node yet',
                    ].join(' · '),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _Badge extends StatelessWidget {
  const _Badge({required this.text});

  final String text;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: Space.s, vertical: 3),
      decoration: BoxDecoration(
        color: Palette.night.withValues(alpha: 0.7),
        borderRadius: BorderRadius.circular(Corner.s),
      ),
      child: Text(
        text,
        style: Theme.of(
          context,
        ).textTheme.labelSmall?.copyWith(color: Palette.moon),
      ),
    );
  }
}

/// An author's name for a menu, or "them" without one.
String shownAuthor(String name) => name.isEmpty ? 'them' : name;
