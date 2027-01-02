import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/activity_notifications.dart';
import 'package:osp_app/activity_words.dart';
import 'package:osp_app/node.dart';
import 'package:osp_app/node_warning.dart';
import 'package:osp_app/screens/activity_screen.dart';
import 'package:osp_app/screens/community_thread_screen.dart';
import 'package:osp_app/screens/sponsoring_screen.dart';
import 'package:osp_app/screens/subscriptions_screen.dart';
import 'package:osp_app/screens/suggested_writers_screen.dart';
import 'package:osp_app/screens/thread_screen.dart';
import 'package:osp_app/src/rust/api/osp.dart';
import 'package:osp_app/uploads.dart';

import 'subscriptions_fixture.dart' show expectHonestWords;

const _gardeners =
    '1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e';

/// 09:00 on 24 December, where the phone is.
final _open = DateTime(2026, 12, 24, 9);
final _now = DateTime(2026, 12, 16, 12);

/// What the node tells of Gardeners, as [kind], with [who] in it.
ActivityItem _about(
  String kind, {
  String? who,
  int seq = 1,
  String? key,
  bool done = false,
  DateTime? openUntil,
  String? name = 'Gardeners',
  String? post,
  String? reply,
  List<ActivityName>? people,
  int count = 1,
  String text = '',
}) => ActivityItem(
  key: key ?? 'community:$kind:$seq',
  seq: seq,
  atMs: _now.millisecondsSinceEpoch,
  read: false,
  kind: kind,
  post: post,
  reply: reply,
  postText: '',
  people:
      people ?? [if (who != null) ActivityName(identity: 'id-$who', name: who)],
  count: count,
  text: text,
  waiting: false,
  community: ActivityCommunity(
    id: _gardeners,
    name: name,
    untilMs: openUntil?.millisecondsSinceEpoch,
    done: done,
  ),
);

final _liked = ActivityItem(
  key: 'liked:9',
  seq: 9,
  atMs: _now.millisecondsSinceEpoch,
  read: false,
  kind: 'liked',
  postText: 'A walk by the river',
  people: const [ActivityName(identity: 'id-Jimmy', name: 'Jimmy')],
  count: 1,
  text: '',
  waiting: false,
);

NodeStatus _status({int unread = 0, int communityUnread = 0}) => NodeStatus(
  name: 'Kim',
  version: '0.1.0',
  uptimeSecs: 3600,
  follows: 2,
  followers: 1,
  devices: 1,
  relayConnected: true,
  problems: const [],
  path: 'direct',
  trustRequests: 0,
  replyRequests: 0,
  activityUnread: unread,
  communityActivityUnread: communityUnread,
  overTor: false,
  torStarting: false,
  hostedPosts: 0,
  servedLatelyBytes: 0,
  spaceBytes: 0,
  lookedForPeople: true,
);

/// Kim's node, as far as Activity goes: it leaves out what's about
/// communities unless it's asked for them, as the node does.
class FakeApp implements OspApp {
  List<ActivityItem> entries = [];
  final asked = <bool>[];
  final read = <(int?, bool)>[];

  /// The phone can't reach the node.
  bool offline = false;

  /// It answers, and not with a page of Activity.
  bool noPage = false;

  /// Set, a page asked for now comes only when this completes, or not at all
  /// if it completes with an error.
  Completer<void>? hold;

  @override
  Future<NodeStatus> status() async {
    if (offline) throw Exception('the node is out of reach');
    return _status();
  }

  @override
  Future<ActivityPage> activity({
    int? before,
    required int limit,
    required bool communities,
  }) async {
    asked.add(communities);
    if (offline || noPage) throw Exception('the node is out of reach');
    final page = [
      for (final e in entries)
        if ((communities || e.community == null) &&
            (before == null || e.seq < before))
          e,
    ];
    await hold?.future;
    return ActivityPage(
      entries: page.take(limit).toList(),
      unread: page.length,
      more: page.length > limit,
    );
  }

  @override
  Future<Post> showPost({required String id}) async => Post(
    regions: const [],
    id: id,
    author: 'Kim',
    authorIdentity: 'id-Kim',
    published: '2026-12-16T00:00:00Z',
    text: 'Carrots',
    media: const [],
    resharerHosts: false,
    liked: false,
    opened: false,
  );

  @override
  Future<void> activityRead({
    required List<String> keys,
    int? through,
    required bool communities,
  }) async => read.add((through, communities));

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName}');
}

void main() {
  test('each entry says what happened and in which community', () {
    String line(
      String kind, {
      String? who,
      bool done = false,
      String? name = 'Gardeners',
    }) => activityLine(_about(kind, who: who, done: done, name: name));
    // ADR 0048 §5.7's own words.
    expect(
      line('writer_offer', who: 'Bob'),
      'Bob recognized you as a Writer in Gardeners. Accept?',
    );
    // Her node has no name for the moderator.
    expect(
      line('writer_offer', who: ''),
      'A moderator recognized you as a Writer in Gardeners. Accept?',
    );
    expect(
      line('writer_offer', who: 'Bob', done: true),
      'You accepted being a Writer in Gardeners',
    );
    expect(
      line('writer_suggested', who: 'Jimmy'),
      'Jimmy was suggested as a Writer in Gardeners',
    );
    expect(
      line('writer_suggested', who: ''),
      'Someone was suggested as a Writer in Gardeners',
    );
    expect(line('membership_earned'), "You're a member of Gardeners now");
    for (final kind in [
      'community_no_node',
      'community_no_room',
      'community_stopped',
    ]) {
      expect(line(kind), "Gardeners isn't arriving any more");
    }
    expect(
      line('leaving_undelivered'),
      "Your leaving of Gardeners couldn't be delivered",
    );
    // Its founding record is gone from her node: the start of its code.
    expect(
      line('leaving_undelivered', name: null),
      "Your leaving of 1e1e1e1e1e couldn't be delivered",
    );
    // One or two nodes confirmed it, so that isn't said of it.
    expect(
      line('leaving_few_confirmed'),
      'Fewer than 3 nodes confirmed your leaving of Gardeners',
    );
    expect(line('later'), 'Something happened in Gardeners');
  });

  test('and under it what more there is to know', () {
    String? more(String kind, {bool done = false, DateTime? openUntil}) =>
        activityQuote(
          _about(kind, who: 'Bob', done: done, openUntil: openUntil),
          now: _now,
        );
    expect(
      more('writer_offer', openUntil: _open),
      'Open until 09:00 on 24 December',
    );
    expect(more('writer_offer', openUntil: _open, done: true), isNull);
    expect(more('writer_suggested'), isNull);
    expect(
      more('writer_suggested', done: true),
      'A moderator has recognized them',
    );
    expect(
      more('membership_earned'),
      'Your membership renews on its own while your node keeps helping.',
    );
    expect(
      more('community_no_node'),
      'Your node has no node to pull it from. You can add a contact.',
    );
    expect(
      more('community_no_room'),
      'It needs more room than its share of your community budget.',
    );
    expect(more('community_stopped'), isNull);
    expect(
      more('leaving_undelivered'),
      "No other node confirmed it in 30 days. It'll go out if you subscribe "
      'again.',
    );
    expect(
      more('leaving_few_confirmed'),
      "It did reach the community. There's nothing you need to do.",
    );
  });

  test('who answered her is said with how many, once for each thing', () {
    const bob = ActivityName(identity: 'id-Bob', name: 'Bob');
    const jo = ActivityName(identity: 'id-Jo', name: 'Jo');
    // Somebody who hasn't shown who they are there.
    const newcomer = ActivityName(identity: '8a88e3dd7409f195', name: '');
    String line(
      String kind,
      List<ActivityName> people,
      int count, {
      String? reply,
    }) => activityLine(
      _about(kind, people: people, count: count, post: 'p', reply: reply),
    );
    expect(
      line('community_replied', [bob], 1),
      'Bob replied to your post in Gardeners',
    );
    expect(
      line('community_replied', [bob, jo], 5),
      'Bob, Jo and 3 others replied to your post in Gardeners',
    );
    expect(
      line('community_reacted', [jo, newcomer], 2, reply: 'r'),
      'Jo and 8a88e3dd74 reacted to your reply in Gardeners',
    );
    expect(
      line('community_reacted', [newcomer], 1000),
      '8a88e3dd74 and 999 others reacted to your post in Gardeners',
    );
    // What was said last, or what the reactions are to.
    expect(
      activityQuote(_about('community_replied', text: ' In the evening\n')),
      'In the evening',
    );
    expect(activityQuote(_about('community_reacted')), isNull);
  });

  test('a sponsor, and a post too few saw, in the words of the post', () {
    (String, String?) says(String kind, {DateTime? until}) {
      final e = _about(kind, who: 'Bob', post: 'p', openUntil: until);
      return (activityLine(e), activityQuote(e, now: _now));
    }

    expect(says('sponsor_asked'), (
      'Bob asks you to sponsor a post in Gardeners',
      null,
    ));
    expect(says('sponsored'), (
      'Bob sponsored your post in Gardeners',
      'Your node posted it there.',
    ));
    expect(says('sponsored_waits'), (
      'Bob sponsored your post. Post it in Gardeners?',
      null,
    ));
    expect(says('sponsor_no'), (
      "Bob didn't take on your post in Gardeners",
      'You can ask somebody else.',
    ));
    expect(says('sponsor_cant'), (
      "Bob can't sponsor a post in Gardeners",
      'You can ask somebody else.',
    ));
    expect(says('sponsor_busy'), (
      'Bob had another request of yours in Gardeners, and takes one at a time',
      'You can ask somebody else.',
    ));
    expect(says('sponsor_silent'), (
      'No answer from Bob about your post in Gardeners',
      'The request was open for 14 days. You can ask somebody else.',
    ));
    expect(says('post_not_confirmed', until: _open), (
      "Your post in Gardeners wasn't confirmed",
      "Too few members' nodes saw it in its first day. It's shown there until "
          '2026-12-24.',
    ));
    expect(
      says('post_not_confirmed', until: DateTime(2026, 12, 15)).$2,
      "Too few members' nodes saw it in its first day. It isn't shown there "
      'any more.',
    );
  });

  test('a notification says it in the same words', () {
    final notice = noticeFor(
      [_about('writer_offer', who: 'Bob', openUntil: DateTime(2101, 3, 3, 9))],
      1,
      0,
    )!;
    expect(
      notice.title,
      'Bob recognized you as a Writer in Gardeners. Accept?',
    );
    expect(notice.body, 'Open until 09:00 on 3 March 2101');
    final two = noticeFor([_liked, _about('membership_earned')], 2, 0)!;
    expect(two.title, '2 new in Activity');
    expect(two.lines, [
      'Jimmy liked your post “A walk by the river”',
      "You're a member of Gardeners now",
    ]);
  });

  test('what waits is counted with communities only while they show', () {
    final status = _status(unread: 2, communityUnread: 3);
    expect(unreadActivity(status, communities: false), 2);
    expect(unreadActivity(status, communities: true), 5);
  });

  group('the screen', () {
    late Directory root;
    late FakeApp app;
    late HomeNode node;
    Widget? opened;
    // Done once she closes the page Activity opened.
    late Completer<void> closed;

    setUp(() {
      root = Directory.systemTemp.createTempSync('community_activity_test');
      app = FakeApp();
      node = HomeNode.forTests(
        app,
        UploadsFolder(
          Directory('${root.path}/uploads'),
          pickerDir: Directory('${root.path}/cache'),
        ),
      );
      node.paired = const NodeInfo(
        name: 'Kim',
        identity: 'id-Kim',
        paired: '2026-11-21T00:00:00Z',
      );
      opened = null;
    });
    tearDown(() {
      node.dispose();
      root.deleteSync(recursive: true);
    });

    Future<void> open(WidgetTester tester) async {
      await tester.pumpWidget(
        MaterialApp(
          home: ActivityScreen(
            key: UniqueKey(),
            node: node,
            open: (screen) {
              opened = screen;
              return (closed = Completer()).future;
            },
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    testWidgets('says nothing of communities while the Front Page is off, '
        'and marks nothing of them as read', (tester) async {
      app.entries = [_about('membership_earned', seq: 10), _liked];
      await open(tester);
      expect(find.textContaining('Gardeners'), findsNothing);
      expect(find.textContaining('Jimmy liked your post'), findsOne);
      expect(app.asked, [false]);
      expect(app.read, [(9, false)]);

      // Turned on, they're there, new to her still.
      node.setFrontPage(true);
      await open(tester);
      expect(find.text("You're a member of Gardeners now"), findsOne);
      expect(find.textContaining('Jimmy liked your post'), findsOne);
      expect(app.asked, [false, true]);
      expect(app.read, [(9, false), (10, true)]);
      expectHonestWords(tester);
    });

    testWidgets('opens each entry where it can be dealt with', (tester) async {
      node.setFrontPage(true);
      app.entries = [
        _about('writer_offer', seq: 7, who: 'Bob', openUntil: _open),
        _about('writer_suggested', seq: 6, who: 'Jimmy'),
        _about('membership_earned', seq: 5),
        _about('community_no_node', seq: 4),
        _about('leaving_undelivered', seq: 3),
        _about('leaving_few_confirmed', seq: 2),
      ];
      await open(tester);
      expectHonestWords(tester);
      Future<Widget> opens(String line) async {
        await tester.tap(find.textContaining(line));
        await tester.pump();
        return opened!;
      }

      for (final line in [
        'Bob recognized you as a Writer',
        "You're a member of Gardeners now",
        "Gardeners isn't arriving any more",
      ]) {
        final page = await opens(line);
        expect(page, isA<SubscriptionScreen>(), reason: line);
        expect((page as SubscriptionScreen).id, _gardeners);
      }
      final suggested = await opens('Jimmy was suggested as a Writer');
      expect(suggested, isA<SuggestedWritersScreen>());
      expect((suggested as SuggestedWritersScreen).id, _gardeners);
      // She isn't subscribed any more, so there's no page of it.
      for (final line in [
        'Your leaving of Gardeners',
        'Fewer than 3 nodes confirmed your leaving of Gardeners',
      ]) {
        expect(await opens(line), isA<SubscriptionsScreen>(), reason: line);
      }
    });

    testWidgets('opens a thread at what was answered, and a post of hers', (
      tester,
    ) async {
      node.setFrontPage(true);
      app.entries = [
        _about(
          'community_replied',
          seq: 5,
          who: 'Bob',
          post: 'tomatoes',
          reply: 'mine',
          text: 'In the evening',
        ),
        _about('community_reacted', seq: 4, who: 'Jo', post: 'beans'),
        _about('sponsor_asked', seq: 3, who: 'Lee', post: 'theirs'),
        _about('sponsor_no', seq: 2, who: 'Ada', post: 'carrots'),
      ];
      await open(tester);
      expectHonestWords(tester);
      expect(find.textContaining('In the evening'), findsOne);

      for (final (line, post, under) in [
        ('Bob replied to your reply', 'tomatoes', 'mine'),
        ('Jo reacted to your post', 'beans', null),
      ]) {
        final reads = app.asked.length;
        await tester.tap(find.textContaining(line));
        await tester.pumpAndSettle();
        final thread = tester.widget<CommunityThreadScreen>(
          find.byType(CommunityThreadScreen),
        );
        expect(
          (thread.community, thread.post, thread.under),
          (_gardeners, post, under),
        );
        await tester.pageBack();
        await tester.pumpAndSettle();
        expect(app.asked.length, reads + 1, reason: 'read again');
      }

      await tester.tap(find.textContaining('Lee asks you to sponsor'));
      await tester.pump();
      expect(opened, isA<SponsorRequestsScreen>());
      opened = null;
      await tester.tap(find.textContaining("Ada didn't take on your post"));
      await tester.pump();
      expect((opened as ThreadScreen).post.id, 'carrots');
    });

    testWidgets('is read again once she is back from a page it opened', (
      tester,
    ) async {
      node.setFrontPage(true);
      ActivityItem offer({int seq = 10, bool done = false}) => _about(
        'writer_offer',
        seq: seq,
        key: 'offer',
        who: 'Bob',
        openUntil: _open,
        done: done,
      );
      app.entries = [offer(), _liked];
      await open(tester);
      await tester.tap(find.textContaining('Accept?'));
      await tester.pump();
      expect(opened, isA<SubscriptionScreen>());

      // She accepts it there. The node isn't asked until she's back.
      app.entries = [offer(done: true), _liked];
      await tester.pumpAndSettle();
      expect(app.asked, [true]);
      closed.complete();
      await tester.pumpAndSettle();
      expect(app.asked, [true, true]);
      expect(find.textContaining('Accept?'), findsNothing);
      expect(find.text('You accepted being a Writer in Gardeners'), findsOne);
      expect(find.textContaining('Jimmy liked your post'), findsOne);
    });

    testWidgets('keeps the earlier entries she asked for when it is read '
        'again, and each of them once', (tester) async {
      node.setFrontPage(true);
      ActivityItem entry(int seq, {String? key, bool done = false}) => _about(
        key == null ? 'membership_earned' : 'writer_offer',
        seq: seq,
        key: key,
        name: 'Garden $seq',
        who: key == null ? null : 'Bob',
        openUntil: _open,
        done: done,
      );
      // The offer is among the earlier ones: 50 are shown at first.
      app.entries = [
        for (var seq = 60; seq > 0; seq--)
          entry(seq, key: seq == 2 ? 'offer' : null),
      ];
      await open(tester);
      final list = find.byType(Scrollable).first;
      await tester.scrollUntilVisible(
        find.text('Earlier'),
        300,
        scrollable: list,
      );
      await tester.tap(find.text('Earlier'));
      await tester.pumpAndSettle();
      await tester.scrollUntilVisible(
        find.textContaining('Accept?'),
        300,
        scrollable: list,
      );
      await tester.tap(find.textContaining('Accept?'));
      await tester.pump();

      // What changed takes a later place.
      app.entries = [
        entry(61, key: 'offer', done: true),
        for (final e in app.entries)
          if (e.key != 'offer') e,
      ];
      closed.complete();
      await tester.pumpAndSettle();
      expect(find.textContaining('Accept?'), findsNothing);
      // The oldest is still there, and nothing earlier is left to ask for.
      await tester.scrollUntilVisible(
        find.text("You're a member of Garden 1 now"),
        300,
        scrollable: list,
      );
      expect(find.text('Earlier'), findsNothing);
      await tester.scrollUntilVisible(
        find.text('You accepted being a Writer in Garden 61'),
        -300,
        scrollable: list,
      );
    });

    group('when the app comes back,', () {
      void goes(WidgetTester tester, List<AppLifecycleState> states) =>
          states.forEach(tester.binding.handleAppLifecycleStateChanged);
      void leave(WidgetTester tester) => goes(tester, const [
        AppLifecycleState.inactive,
        AppLifecycleState.hidden,
        AppLifecycleState.paused,
      ]);
      void back(WidgetTester tester) => goes(tester, const [
        AppLifecycleState.hidden,
        AppLifecycleState.inactive,
        AppLifecycleState.resumed,
      ]);

      /// What Android's notifications are told from here on: 1 is
      /// Activity's, and 2 the warning that her node can't be reached.
      List<String> notices(WidgetTester tester) {
        final told = <String>[];
        const channel = MethodChannel(
          'dexterous.com/flutter/local_notifications',
        );
        final messenger = tester.binding.defaultBinaryMessenger;
        AndroidFlutterLocalNotificationsPlugin.registerWith();
        messenger.setMockMethodCallHandler(channel, (call) async {
          final about = call.arguments;
          told.add('${call.method} ${about is Map ? about['id'] : about}');
          return null;
        });
        hasActivityNotice = true;
        addTearDown(() {
          hasActivityNotice = false;
          messenger.setMockMethodCallHandler(channel, null);
        });
        return told;
      }

      const gone = "Gardeners isn't arriving any more";
      const member = "You're a member of Gardeners now";

      testWidgets('it is read again, what is new is marked read, and its own '
          'notification goes and no other', (tester) async {
        final told = notices(tester);
        node.setFrontPage(true);
        app.entries = [_about('community_no_node', seq: 10), _liked];
        await open(tester);
        expect(find.text(gone), findsOne);
        expect(app.asked.length, 1);
        expect(app.read, [(10, true)]);
        told.clear();

        // Two days go by. The community is back, and she's a member.
        leave(tester);
        app.entries = [_about('membership_earned', seq: 12), _liked];
        await tester.pumpAndSettle();
        expect(app.asked.length, 1, reason: 'not in the background');
        back(tester);
        await tester.pumpAndSettle();
        expect(app.asked, [true, true]);
        expect(find.text(gone), findsNothing);
        expect(find.text(member), findsOne);
        expect(app.read, [(10, true), (12, true)]);
        expect(told, ['cancel 1']);

        // A look at the phone's own settings over it isn't coming back.
        goes(tester, const [
          AppLifecycleState.inactive,
          AppLifecycleState.resumed,
        ]);
        await tester.pumpAndSettle();
        expect(app.asked.length, 2);
      });

      testWidgets('and her node is out of reach, no notification goes, and it '
          'is read once more when the node answers', (tester) async {
        final told = notices(tester);
        node.setFrontPage(true);
        app.entries = [_about('community_no_node', seq: 10)];
        await open(tester);
        told.clear();

        // The warning that her node can't be reached is up.
        leave(tester);
        final unanswered = File('${root.path}/node-unanswered');
        unanswered.writeAsStringSync('{"since": 0, "told": true}');
        node.warning = NodeWarning(root.path);
        app.offline = true;
        app.entries = [_about('membership_earned', seq: 12)];
        back(tester);
        await tester.pumpAndSettle();
        expect(app.asked.length, 2);
        expect(find.textContaining("Couldn't load your activity"), findsOne);
        expect(find.text(gone), findsOne);
        expect(told, isEmpty);
        expect(app.read.length, 1, reason: 'she saw nothing new');

        // Nor does it answer the app's own check, so it isn't asked.
        await node.checkStatus();
        await tester.pumpAndSettle();
        expect(app.asked.length, 2);
        expect(told, isEmpty);

        // It answers. The warning goes by the app's own rule.
        app.offline = false;
        await node.checkStatus();
        await tester.pumpAndSettle();
        expect(app.asked.length, 3);
        expect(find.textContaining("Couldn't load"), findsNothing);
        expect(find.text(member), findsOne);
        expect(app.read.last, (12, true));
        expect(told, unorderedEquals(['cancel 1', 'cancel 2']));
        await node.checkStatus();
        await tester.pumpAndSettle();
        expect(app.asked.length, 3, reason: 'once');
      });

      testWidgets(
        'and it fails again once the node answers, it waits for her',
        (tester) async {
          node.setFrontPage(true);
          app.entries = [_about('community_no_node', seq: 10)];
          await open(tester);
          leave(tester);
          app.noPage = true;
          back(tester);
          await tester.pumpAndSettle();
          expect(app.asked.length, 2);
          for (var check = 0; check < 3; check++) {
            await node.checkStatus();
            await tester.pumpAndSettle();
          }
          expect(app.asked.length, 3);
          app.noPage = false;
          leave(tester);
          back(tester);
          await tester.pumpAndSettle();
          expect(app.asked.length, 4);
          expect(find.textContaining("Couldn't load"), findsNothing);
        },
      );

      testWidgets('what comes after she has left again is not taken for seen', (
        tester,
      ) async {
        final told = notices(tester);
        node.setFrontPage(true);
        app.entries = [_about('community_no_node', seq: 10)];
        await open(tester);
        told.clear();
        leave(tester);
        app.entries = [_about('membership_earned', seq: 12)];
        final hold = app.hold = Completer();
        back(tester);
        await tester.pump();
        leave(tester);
        hold.complete();
        await tester.pumpAndSettle();
        expect(app.asked.length, 2);
        expect(app.read.length, 1);
        expect(told, isEmpty);

        app.hold = null;
        back(tester);
        await tester.pumpAndSettle();
        expect(app.asked.length, 3);
        expect(app.read.last, (12, true));
        expect(told, ['cancel 1']);
      });

      testWidgets('a read from before says nothing any more', (tester) async {
        node.setFrontPage(true);
        app.entries = [_about('membership_earned', seq: 12)];
        final first = app.hold = Completer();
        await tester.pumpWidget(
          MaterialApp(
            home: ActivityScreen(node: node, open: (_) async {}),
          ),
        );
        await tester.pump();
        leave(tester);
        app.hold = null;
        back(tester);
        await tester.pumpAndSettle();
        expect(find.text(member), findsOne);
        // The connection it waited on was let go in the background.
        first.completeError(Exception('the connection was lost'));
        await tester.pumpAndSettle();
        expect(find.textContaining("Couldn't load"), findsNothing);
      });

      testWidgets('the earlier entries she had asked for stay', (tester) async {
        node.setFrontPage(true);
        app.entries = [
          for (var seq = 60; seq > 0; seq--)
            _about('membership_earned', seq: seq, name: 'Garden $seq'),
        ];
        await open(tester);
        final list = find.byType(Scrollable).first;
        Future<void> scrollTo(Finder what, double by) =>
            tester.scrollUntilVisible(what, by, scrollable: list);
        await scrollTo(find.text('Earlier'), 300);
        await tester.tap(find.text('Earlier'));
        await tester.pumpAndSettle();
        leave(tester);
        app.entries = [
          _about('membership_earned', seq: 61, name: 'Garden 61'),
          ...app.entries,
        ];
        back(tester);
        await tester.pumpAndSettle();
        await scrollTo(find.text("You're a member of Garden 1 now"), 300);
        await scrollTo(find.text("You're a member of Garden 61 now"), -300);
      });

      testWidgets('with a page over it, it is read when she is back on it, and '
          'once', (tester) async {
        final told = notices(tester);
        final over = GlobalKey<NavigatorState>();
        Future<void> push() => over.currentState!.push<void>(
          MaterialPageRoute(builder: (_) => const Text('over it')),
        );
        node.setFrontPage(true);
        app.entries = [_about('community_no_node', seq: 10)];
        await tester.pumpWidget(
          MaterialApp(
            navigatorKey: over,
            home: ActivityScreen(node: node, open: (_) => push()),
          ),
        );
        await tester.pumpAndSettle();
        // One it opened itself, and one a notification did.
        for (final (reads, opens) in [
          (1, () async => tester.tap(find.text(gone))),
          (2, () async => unawaited(push())),
        ]) {
          await opens();
          await tester.pumpAndSettle();
          expect(find.text('over it'), findsOne);
          told.clear();
          leave(tester);
          back(tester);
          await tester.pumpAndSettle();
          expect(app.asked.length, reads);
          expect(told, isEmpty);
          over.currentState!.pop();
          await tester.pumpAndSettle();
          expect(app.asked.length, reads + 1);
          expect(told, ['cancel 1']);
        }
      });
    });

    testWidgets("one a newer node sends says it can't be shown, and opens "
        'nothing', (tester) async {
      app.entries = [
        ActivityItem(
          key: 'later:1',
          seq: 1,
          atMs: _now.millisecondsSinceEpoch,
          read: false,
          kind: 'unknown',
          postText: '',
          people: const [],
          count: 0,
          text: '',
          waiting: false,
        ),
      ];
      await open(tester);
      final line = find.text("Something this version of the app can't show");
      expect(line, findsOne);
      expect(find.textContaining('Update the app to see it.'), findsOne);
      await tester.tap(line);
      await tester.pump();
      expect(opened, isNull);
    });
  });
}
