import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/communities.dart' as subs;
import 'package:osp_app/community_notes.dart';
import 'package:osp_app/community_words.dart';
import 'package:osp_app/node.dart';
import 'package:osp_app/osp_codes.dart';
import 'package:osp_app/screens/community_look_screen.dart';
import 'package:osp_app/screens/community_screen.dart';
import 'package:osp_app/screens/community_thread_screen.dart';
import 'package:osp_app/screens/front_page_tab.dart';
import 'package:osp_app/screens/subscribe_sheet.dart';
import 'package:osp_app/src/rust/api/osp.dart';
import 'package:osp_app/uploads.dart';
import 'package:osp_app/widgets/community_check.dart' show readContacts;

import 'community_fixture.dart';
import 'looked_thread_test.dart' show lookedAt;
import 'plain_words.dart';

/// Her node, and the nodes that show her communities she doesn't carry.
class LinksApp extends FakeApp {
  /// Each request that leaves her node, or is about a link, in order.
  final asked = <String>[];

  /// What of a link into a community of hers is here.
  LinkedIn linked = LinkedIn.here;

  /// The visit her node kept of it is over: the next look begins another.
  bool visitOver = false;
  Completer<void>? opening;

  /// What each node shows, by how often it was asked. One that isn't here
  /// doesn't answer.
  final shows = <String, LookedAt Function(int times)>{};
  Completer<void>? showing;
  LookedInThread Function(int times) talk = (_) =>
      const LookedInThread(replies: [], more: false, full: false);
  final _times = <String, int>{};
  List<CommunityLook> looks = [];
  final codesFor = <(String, String?, String?)>[];

  int _time(String what) {
    asked.add(what);
    return _times[what] = (_times[what] ?? 0) + 1;
  }

  @override
  Future<LinkedIn> communityLinked({
    required String id,
    required String post,
    String? reply,
    required List<String> nodes,
  }) async {
    asked.add('linked $id $post $reply from ${nodes.join(' ')}');
    await opening?.future;
    return linked;
  }

  @override
  Future<LookedAt> communityLook({
    required String id,
    required String from,
  }) async {
    final times = _time('look $from');
    visitOver = false;
    await showing?.future;
    final show = shows[from];
    if (show == null) throw Exception('no connection to that node');
    return show(times);
  }

  @override
  Future<LookedInThread> communityLookIn({
    required String id,
    required String post,
    required String from,
  }) async {
    final times = _time('look in $post from $from');
    if (visitOver) throw Exception("read the community's threads first");
    return talk(times);
  }

  @override
  Future<List<CommunityLook>> communityLooks() async => looks;

  @override
  Future<void> communityLookForget({required String id}) async {
    asked.add('forget $id');
    looks = [
      for (final l in looks)
        if (l.id != id) l,
    ];
  }

  @override
  Future<String> codeForCommunity({
    required String id,
    String? post,
    String? reply,
  }) async {
    codesFor.add((id, post, reply));
    return 'osp:community/$id?from=mine';
  }

  @override
  Future<CommunityCode> communityCode({required String code}) async =>
      read ?? const CommunityCode(id: 'gardeners', nodes: ['alices']);
  CommunityCode? read;

  @override
  bool communityOneEmoji({required String text}) =>
      const {'👍', '🌱'}.contains(text);
}

LookedAtPost lookedAtPost(
  String id, {
  String author = '8a88f00d5e1122334455',
  String text = 'Tomatoes are in',
  int files = 0,
  CommunityNotShown? gone,
}) => LookedAtPost(
  id: id,
  authorIdentity: author,
  placedMs: start,
  text: gone == null ? text : '',
  files: files,
  notShown: gone,
);

CommunitySub gardeners({
  CommunityState state = CommunityState.active,
  CommunityCheckState? check,
}) => CommunitySub(
  id: 'gardeners',
  name: 'Gardeners',
  state: state,
  sinceMs: start,
  heldBytes: 0,
  files: 0,
  recordsBytes: 0,
  shareBytes: 0,
  conditions: const [],
  recognizedMember: false,
  check: check,
  contacts: const [],
);

/// She asked to subscribe, and her node is still looking for the founding
/// record.
CommunitySub beingChecked() => gardeners(
  state: CommunityState.checking,
  check: const CommunityCheckState(
    id: 'gardeners',
    leftMs: 60000,
    afterPause: false,
    contacts: [],
    asked: 1,
  ),
);

void main() {
  late Directory root;
  late LinksApp app;
  late HomeNode node;
  late List<String> shared;

  setUp(() {
    root = Directory.systemTemp.createTempSync('community_links_test');
    app = LinksApp();
    node =
        HomeNode.forTests(
            app,
            UploadsFolder(
              Directory('${root.path}/uploads'),
              pickerDir: Directory('${root.path}/cache'),
            ),
          )
          ..paired = const NodeInfo(name: 'Lee', identity: 'id-Lee', paired: '')
          ..reachability = Reachability.online
          ..frontPage = true
          ..notes = CommunityNotes(File('${root.path}/notes.json'));
    shared = [];
    shareSheet = (text, subject) async => shared.add(text);
  });
  tearDown(() {
    node.dispose();
    root.deleteSync(recursive: true);
  });

  /// Opens [link] as a tap on it does.
  Future<void> open(
    WidgetTester tester, {
    String? post,
    String? reply,
    List<String> nodes = const ['alices'],
    bool settle = true,
  }) async {
    phoneSized(tester);
    final code = SharedCode(
      code: 'osp:community/gardeners?from=alices',
      invite: '',
      actor: '',
      community: SharedCommunity(
        id: 'gardeners',
        post: post,
        reply: reply,
        nodes: nodes,
      ),
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => openOspCode(context, node, code),
              child: const Text('the link'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('the link'));
    if (settle) await tester.pumpAndSettle();
  }

  group('a link into a community of hers', () {
    setUp(() => app.subs = [gardeners()]);

    testWidgets('opens the community', (tester) async {
      await open(tester);
      expect(find.byType(CommunityScreen), findsOneWidget);
      expect(find.text('Gardeners'), findsOneWidget);
      expect(app.asked, isEmpty);
    });

    testWidgets('opens a thread', (tester) async {
      app.replies = (_, _) => view([said('a', text: 'Mine too')]);
      await open(tester, post: 'tomatoes');
      expect(find.text('Mine too'), findsOneWidget);
      expect(app.threadsAsked.first, (null, null));
      expect(app.asked, ['linked gardeners tomatoes null from alices']);
    });

    testWidgets('opens at a reply, once her node has looked for it', (
      tester,
    ) async {
      app
        ..opening = Completer()
        ..replies = ((under, _) => view(
          [said('a1', under: 'a', text: 'Under it')],
          above: [said('a', text: 'Linked')],
        ));
      await open(tester, post: 'tomatoes', reply: 'a', settle: false);
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      expect(find.text('Opening it…'), findsOneWidget);
      app.opening!.complete();
      await tester.pumpAndSettle();
      expect(find.text('Opening it…'), findsNothing);
      expect(app.asked, ['linked gardeners tomatoes a from alices']);
      expect(app.threadsAsked.first, ('a', null));
      expect(find.text('Linked'), findsOneWidget);
      expect(find.text('Under it'), findsOneWidget);
    });

    testWidgets('opens nothing once she has gone back', (tester) async {
      app.opening = Completer();
      await open(tester, post: 'tomatoes', reply: 'a', settle: false);
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      await tester.binding.handlePopRoute();
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      expect(find.text('Opening it…'), findsNothing);
      app.opening!.complete();
      await tester.pumpAndSettle();
      // The page she was on is there, and nothing over it.
      expect(find.text('the link'), findsOneWidget);
      expect(find.byType(CommunityThreadScreen), findsNothing);
    });

    testWidgets('tapped twice, opens once', (tester) async {
      app.opening = Completer();
      await open(tester, post: 'tomatoes', reply: 'a', settle: false);
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      // The dialog is over the button, and another app can open it again.
      final button = tester.widget<TextButton>(find.byType(TextButton).first);
      button.onPressed!();
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      expect(find.text('Opening it…'), findsOneWidget);
      app.opening!.complete();
      await tester.pumpAndSettle();
      expect(find.byType(CommunityThreadScreen), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.text('the link'), findsOneWidget);
      expect(find.byType(CommunityThreadScreen), findsNothing);
      expect(find.text('Opening it…'), findsNothing);
    });

    testWidgets('says no more that a reply is missing once it is there', (
      tester,
    ) async {
      var here = false;
      app
        ..linked = LinkedIn.noReply
        ..found = const CommunityLookedFor(
          replies: 1,
          recovered: 0,
          notKept: 0,
          reading: quiet,
        )
        ..replies = ((under, _) {
          if (under == null) return view([said('b', text: 'Another')]);
          if (!here) throw Exception('not on this node');
          return view([], above: [said('a', text: 'The linked one')]);
        });
      await open(tester, post: 'tomatoes', reply: 'a');
      final missing = find.text(noLinkedReplyWords(LinkedIn.noReply)!);
      expect(missing, findsOneWidget);
      final show = find.text('Show the reply from the link');
      // A look that brings nothing of it changes nothing.
      await tester.tap(find.text('Look for more'));
      await tester.pumpAndSettle();
      expect(missing, findsOneWidget);
      expect(show, findsNothing);
      here = true;
      await tester.tap(find.text('Look for more'));
      await tester.pumpAndSettle();
      expect(missing, findsNothing);
      await tester.tap(show);
      await tester.pumpAndSettle();
      expect(find.text('The linked one'), findsOneWidget);
    });

    testWidgets('is looked at while her node still looks for it', (
      tester,
    ) async {
      app
        ..subs = [beingChecked()]
        ..shows['alices'] = ((_) => const LookedAt(
          name: 'Gardeners',
          posts: [],
          more: false,
          full: false,
        ));
      await open(tester, post: 'tomatoes');
      expect(find.byType(CommunityLookScreen), findsOneWidget);
      // Nor is it hers after the sheet, until that has come to an end.
      await tester.tap(find.text('Subscribe'));
      await tester.pumpAndSettle();
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.byType(CommunityLookScreen), findsOneWidget);
      expect(find.byType(CommunityScreen), findsNothing);
    });

    testWidgets('opens at a reply its author deleted, in its place', (
      tester,
    ) async {
      app.replies = (under, _) => view(
        [said('a1', under: 'a', text: 'Under it')],
        above: [said('a', gone: CommunityNotShown.deleted)],
      );
      await open(tester, post: 'tomatoes', reply: 'a');
      expect(find.text('Deleted by its author'), findsOneWidget);
      expect(find.text('Under it'), findsOneWidget);
    });

    testWidgets('says that a reply is not there, and offers to look', (
      tester,
    ) async {
      app.replies = (_, _) => view([said('b', text: 'Another')]);
      for (final how in [
        LinkedIn.noReply,
        LinkedIn.notAsked,
        LinkedIn.checking,
        LinkedIn.notKept,
      ]) {
        app.linked = how;
        await open(tester, post: 'tomatoes', reply: 'a');
        expect(find.text(noLinkedReplyWords(how)!), findsOneWidget);
        expect(find.text('Another'), findsOneWidget);
        expect(find.text('Look for more'), findsOneWidget);
        expectPlainWords(tester);
        await tester.pumpWidget(const SizedBox());
      }
      expect(app.threadsAsked.every((t) => t.$1 == null), true);
    });

    testWidgets('says that her node lacks the post', (tester) async {
      app.linked = LinkedIn.noPost;
      await open(tester, post: 'tomatoes', reply: 'a');
      expect(find.text(noLinkedPostWords('Gardeners')), findsOneWidget);
      expect(find.byType(CommunityThreadScreen), findsNothing);
    });
  });

  testWidgets('a link opens nothing with the Front Page off or her node away', (
    tester,
  ) async {
    node.frontPage = false;
    await open(tester, post: 'tomatoes');
    expect(find.text(linkNeedsFrontPageWords), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    node
      ..frontPage = true
      ..reachability = Reachability.offline;
    await open(tester, post: 'tomatoes');
    expect(find.text(linkNeedsNodeWords), findsOneWidget);
    expect(app.asked, isEmpty);
  });

  group('a link into a community she does not carry', () {
    setUp(() {
      app.shows['alices'] = (_) => LookedAt(
        name: 'Gardeners',
        posts: [
          lookedAtPost('tomatoes', files: 3),
          lookedAtPost('beans', text: 'Beans next', files: 1),
          lookedAtPost('spam', gone: CommunityNotShown.blocked),
        ],
        more: false,
        full: false,
      );
    });

    testWidgets('shows it as that node does, and says so', (tester) async {
      await open(tester);
      expect(app.asked, ['look alices']);
      expect(find.text('Gardeners'), findsOneWidget);
      expect(find.text(lookingWords('Gardeners')), findsOneWidget);
      // Nobody's name, and no files.
      expect(find.textContaining('8a88f00d5e  ·'), findsNWidgets(2));
      expect(find.text(filesWords(3)), findsOneWidget);
      expect(
        find.text('1 photo or video. It opens when you subscribe.'),
        findsOneWidget,
      );
      expect(find.text('Someone you blocked'), findsOneWidget);
      expect(app.opened, isEmpty);

      await tester.tap(find.text("What's checked"));
      await tester.pumpAndSettle();
      for (final (begins, goesOn) in lookingChecked) {
        expect(find.textContaining('$begins$goesOn'), findsOneWidget);
      }
      expectPlainWords(tester);
    });

    testWidgets('opens at the reply, with what it answers', (tester) async {
      app.talk = (_) => LookedInThread(
        replies: [
          lookedAt('a', text: 'First', checked: LookedAtStanding.founding),
          lookedAt('a1', under: 'a', text: 'Linked'),
          lookedAt('a1x', under: 'a1', text: 'Under it'),
          lookedAt('b', text: 'Beside it'),
          lookedAt('c', text: '👍', author: 'jo'),
        ],
        more: false,
        full: false,
      );
      await open(tester, post: 'tomatoes', reply: 'a1');
      expect(app.asked, ['look alices', 'look in tomatoes from alices']);
      for (final text in ['Linked', 'Under it']) {
        expect(find.text(text), findsOneWidget, reason: text);
      }
      // It's at the top, whatever it answers, and is named to somebody who
      // hears the page.
      expect(find.text('First'), findsNothing);
      expect(find.text('Beside it'), findsNothing);
      expect(
        find.bySemanticsLabel(RegExp('^The reply from the link')),
        findsOneWidget,
      );
      await tester.tap(find.text('Show 1 reply above'));
      await tester.pumpAndSettle();
      expect(find.text('First'), findsOneWidget);
      // What each says they are there, and what that's worth.
      expect(find.text('Founding member'), findsOneWidget);
      await tester.tap(find.text('Not checked').first);
      await tester.pumpAndSettle();
      expect(find.text(uncheckedWords), findsOneWidget);
      await tester.tap(find.text('OK'));
      await tester.pumpAndSettle();
      // No field: only the way in.
      expect(find.byType(TextField), findsNothing);
      expect(find.text('Subscribe to reply.'), findsOneWidget);
      expectPlainWords(tester);

      await tester.tap(find.text('See the whole thread'));
      await tester.pumpAndSettle();
      expect(find.text('Beside it'), findsOneWidget);
      expect(find.text('👍 1'), findsOneWidget);
      // Back is the community, which nothing subscribed her to.
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.byType(CommunityLookScreen), findsOneWidget);
      expect(find.text('Beans next'), findsOneWidget);
    });

    testWidgets('reads on for a post and a reply further down', (tester) async {
      app
        ..shows['alices'] = ((times) => LookedAt(
          name: 'Gardeners',
          posts: [
            lookedAtPost('beans'),
            if (times > 1) lookedAtPost('tomatoes', text: 'The linked post'),
          ],
          more: times < 2,
          full: false,
        ))
        ..talk = ((times) => LookedInThread(
          replies: [
            for (var i = 0; i < times; i++) lookedAt('r$i', text: 'Reply $i'),
          ],
          more: true,
          full: false,
        ));
      await open(tester, post: 'tomatoes', reply: 'r2');
      expect(app.asked, [
        'look alices',
        'look alices',
        for (var i = 0; i < 3; i++) 'look in tomatoes from alices',
      ]);
      expect(find.text('The linked post'), findsOneWidget);
      expect(find.text('Reply 2'), findsOneWidget);
      expect(find.text('Reply 1'), findsNothing, reason: "it's beside it");
    });

    testWidgets('says what it did not find, and goes no further by itself', (
      tester,
    ) async {
      app.talk = (times) => LookedInThread(
        replies: [lookedAt('b', text: 'Another')],
        more: true,
        full: false,
      );
      await open(tester, post: 'tomatoes', reply: 'nowhere');
      expect(find.text(noLinkedReplyWords(LinkedIn.noReply)!), findsOneWidget);
      expect(find.text('Another'), findsOneWidget);
      expect(app.asked.where((a) => a.startsWith('look in')), hasLength(11));
      // It may come with a page she asks for.
      app.talk = (_) => LookedInThread(
        replies: [lookedAt('nowhere', text: 'There after all')],
        more: false,
        full: false,
      );
      await tester.tap(find.text('More replies'));
      await tester.pumpAndSettle();
      expect(find.text('There after all'), findsOneWidget);
      expect(find.text(noLinkedReplyWords(LinkedIn.noReply)!), findsNothing);

      await tester.pumpWidget(const SizedBox());
      app.shows['alices'] = (times) => LookedAt(
        name: 'Gardeners',
        posts: [
          lookedAtPost('beans'),
          if (app.asked.length > 30) lookedAtPost('peas', text: 'Peas at last'),
        ],
        more: true,
        full: false,
      );
      await open(tester, post: 'peas');
      expect(find.text(notListedWords), findsOneWidget);
      expect(find.byType(LookedThreadScreen), findsNothing);
      while (app.asked.length <= 30) {
        app.asked.add('something else');
      }
      await tester.tap(find.text('More posts'));
      await tester.pumpAndSettle();
      expect(find.text('Peas at last'), findsOneWidget);
      expect(find.text(notListedWords), findsNothing);
    });

    testWidgets('begins again once what was read of it has gone', (
      tester,
    ) async {
      await open(tester);
      app
        ..asked.clear()
        ..visitOver = true
        ..talk = ((_) => LookedInThread(
          replies: [lookedAt('a', text: 'Still to be read')],
          more: false,
          full: false,
        ));
      await tester.tap(find.text('Beans next'));
      await tester.pumpAndSettle();
      expect(find.text('Still to be read'), findsOneWidget);
      expect(app.asked, [
        'look in beans from alices',
        'look alices',
        'look in beans from alices',
      ]);
      // If that node is off by then, it's said.
      await tester.pageBack();
      await tester.pumpAndSettle();
      app
        ..visitOver = true
        ..shows.clear();
      await tester.tap(find.text('Beans next'));
      await tester.pumpAndSettle();
      expect(find.textContaining('no connection to that node'), findsOneWidget);
    });

    testWidgets('is left by itself once it is forgotten', (tester) async {
      app
        ..looks = [
          CommunityLook(
            id: 'gardeners',
            name: 'Gardeners',
            from: 'alices',
            bytes: 2000000,
            untilMs: start,
          ),
        ]
        ..talk = (_) =>
            const LookedInThread(replies: [], more: true, full: true);
      phoneSized(tester);
      // Two pages of hers are under it.
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => Scaffold(
              body: TextButton(
                onPressed: () => Navigator.push(
                  context,
                  MaterialPageRoute<void>(
                    builder: (context) => Scaffold(
                      body: TextButton(
                        onPressed: () => openCommunityLink(
                          context,
                          node,
                          const SharedCommunity(
                            id: 'gardeners',
                            post: 'tomatoes',
                            nodes: ['alices'],
                          ),
                        ),
                        child: const Text('her second page'),
                      ),
                    ),
                  ),
                ),
                child: const Text('her first page'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('her first page'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('her second page'));
      await tester.pumpAndSettle();
      expect(find.text(noRoomToLookWords), findsOneWidget);
      await tester.tap(find.text('Forget'));
      await tester.pumpAndSettle();
      expect(find.text('her second page'), findsOneWidget);
    });

    testWidgets('says which node is being asked', (tester) async {
      app.showing = Completer();
      await open(tester, settle: false);
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      expect(find.text('Asking Node alices to show it…'), findsOneWidget);
      expect(find.text('Subscribe'), findsNothing);
      app.showing!.complete();
      await tester.pumpAndSettle();
      expect(find.text(lookingWords('Gardeners')), findsOneWidget);
    });

    testWidgets('asks the next node, and says if none shows it', (
      tester,
    ) async {
      await open(tester, nodes: ['off', 'alices']);
      expect(app.asked, ['look off', 'look alices']);
      expect(find.text(lookingWords('Gardeners')), findsOneWidget);

      await tester.pumpWidget(const SizedBox());
      app.asked.clear();
      await open(tester, nodes: ['off', 'gone']);
      expect(app.asked, ['look off', 'look gone']);
      expect(find.text(nobodyShowedWords), findsOneWidget);
      app.shows['gone'] = app.shows['alices']!;
      await tester.tap(find.text('Try again'));
      await tester.pumpAndSettle();
      expect(find.text(lookingWords('Gardeners')), findsOneWidget);
    });

    testWidgets('reads on from the node it was read from before', (
      tester,
    ) async {
      app.looks = [
        CommunityLook(
          id: 'gardeners',
          name: 'Gardeners',
          from: 'alices',
          bytes: 1000,
          untilMs: start,
        ),
      ];
      app.shows['bobs'] = app.shows['alices']!;
      await open(tester, nodes: ['bobs', 'alices']);
      expect(app.asked, ['look alices']);
    });

    testWidgets('makes room for more once one is forgotten', (tester) async {
      CommunityLook look(String id, String name) => CommunityLook(
        id: id,
        name: name,
        from: 'alices',
        bytes: 2000000,
        untilMs: start,
      );
      app
        ..looks = [look('gardeners', 'Gardeners'), look('birds', 'Birds')]
        ..shows['alices'] = (times) => LookedAt(
          name: 'Gardeners',
          posts: [lookedAtPost('tomatoes')],
          more: true,
          full: times < 2,
        );
      await open(tester);
      expect(find.text(noRoomToLookWords), findsOneWidget);
      expect(find.text('More posts'), findsNothing);
      await tester.tap(
        find.descendant(
          of: find.widgetWithText(ListTile, 'Birds'),
          matching: find.text('Forget'),
        ),
      );
      await tester.pumpAndSettle();
      expect(app.asked, ['look alices', 'forget birds', 'look alices']);
      expect(find.text(noRoomToLookWords), findsNothing);
      expect(find.text('More posts'), findsOneWidget);
      expectPlainWords(tester);
    });

    testWidgets('leads to the sheet, and from there to her own page', (
      tester,
    ) async {
      await open(tester, post: 'tomatoes');
      await tester.tap(find.text('Subscribe'));
      await tester.pumpAndSettle();
      expect(find.byType(SubscribeSheet), findsOneWidget);
      expect(find.text('Subscribe to Gardeners'), findsOneWidget);
      // She has looked already.
      expect(find.text('Look first'), findsNothing);
      // Back without it: where she was, and still no subscriber.
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.byType(CommunityLookScreen), findsOneWidget);

      await tester.tap(find.text('Subscribe'));
      await tester.pumpAndSettle();
      app.subs = [gardeners()];
      await node.communities.refresh();
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.byType(CommunityLookScreen), findsNothing);
      expect(find.byType(CommunityScreen), findsOneWidget);
    });

    testWidgets('fits with large letters', (tester) async {
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      app.talk = (_) => LookedInThread(
        replies: [
          for (var i = 0; i < 8; i++)
            lookedAt('$i', under: i == 0 ? null : '${i - 1}'),
        ],
        more: false,
        full: false,
      );
      await open(tester, post: 'tomatoes');
      expect(tester.takeException(), isNull);
      await tester.drag(find.byType(ListView), const Offset(0, -2000));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    });
  });

  testWidgets('the subscribe sheet lets her look first', (tester) async {
    app.shows['alices'] = (_) => LookedAt(
      name: 'Gardeners',
      posts: [lookedAtPost('tomatoes')],
      more: false,
      full: false,
    );
    phoneSized(tester);
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: FrontPageTab(
              node: node,
              open: (screen) => Navigator.push(
                context,
                MaterialPageRoute<void>(builder: (_) => screen),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Subscriptions'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Subscribe with a code'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'gardeners alices');
    await tester.tap(find.text('Next'));
    await tester.pumpAndSettle();
    expect(find.text(lookFirstWords), findsOneWidget);
    expectPlainWords(tester);
    await tester.tap(find.text('Look first'));
    await tester.pumpAndSettle();
    expect(find.text(lookingWords('Gardeners')), findsOneWidget);
    expect(app.asked, ['look alices']);
  });

  testWidgets('the sheet takes a link, and looks at what it names', (
    tester,
  ) async {
    const code = subs.CommunityCode('gardeners', ['alices'], 'tomatoes', 'a');
    subs.CommunityCode? looked;
    Future<void> sheet() async {
      phoneSized(tester);
      await tester.pumpWidget(
        MaterialApp(
          home: SubscribeSheet(
            key: UniqueKey(),
            communities: node.communities,
            code: code,
            onLook: (code) => looked = code,
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    await sheet();
    await tester.tap(find.text('Look first'));
    expect((looked!.post, looked!.reply), ('tomatoes', 'a'));
    // Nothing to look at elsewhere for one that's hers.
    app.subs = [gardeners()];
    await node.communities.refresh();
    await sheet();
    expect(find.text('Look first'), findsNothing);
    app.subs = [beingChecked()];
    await node.communities.refresh();
    await sheet();
    expect(find.text('Look first'), findsOneWidget);
  });

  test('a link into another community is no contact for this one', () async {
    app.read = const CommunityCode(id: 'bakers', nodes: ['alices']);
    final (none, why) = await readContacts(
      node.communities,
      'gardeners',
      'osp:community/bakers?from=alices',
    );
    expect(none, null);
    expect(why, 'That leads into another community.');
    app.read = const CommunityCode(id: 'gardeners', nodes: ['alices']);
    final (taken, _) = await readContacts(node.communities, 'gardeners', 'it');
    expect(taken, ['alices']);
  });

  group('sharing', () {
    setUp(() {
      app
        ..subs = [gardeners()]
        ..replies = (under, _) => view([
          said('a', author: 'Jo', text: 'Mine are still green'),
          said('b', author: 'Lee', own: true, text: 'And mine'),
        ], above: under == null ? [] : [said(under, text: 'Linked words')]);
    });

    Future<void> thread(WidgetTester tester, {String? under}) async {
      phoneSized(tester);
      await tester.pumpWidget(
        MaterialApp(
          home: CommunityThreadScreen(
            node: node,
            community: 'gardeners',
            communityName: 'Gardeners',
            post: 'tomatoes',
            under: under,
            look: ThreadLook(),
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    testWidgets('says once what a link shows, and names nobody', (
      tester,
    ) async {
      await thread(tester);
      await tester.tap(find.byTooltip('Share'));
      await tester.pumpAndSettle();
      expect(find.text(linkShowsWords('Gardeners')), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(app.codesFor, isEmpty);
      await tester.tap(find.byTooltip('Share'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Share'));
      await tester.pumpAndSettle();
      expect(app.codesFor, [('gardeners', 'tomatoes', null)]);
      expect(shared.single, startsWith('“Tomatoes are in”\nIn Gardeners, on'));
      expect(
        shared.single,
        endsWith(codeLink('osp:community/gardeners?from=mine')),
      );
      expect(shared.single, isNot(contains('Alice')));

      // She knows by now, also after the app was closed.
      node.notes = CommunityNotes(File('${root.path}/notes.json'));
      await tester.tap(find.byTooltip('Share'));
      await tester.pumpAndSettle();
      expect(shared, hasLength(2));
    });

    testWidgets('is not for a community that is paused', (tester) async {
      node.notes!.linked('gardeners');
      app.subs = [gardeners(state: CommunityState.paused)];
      await node.communities.refresh();
      await thread(tester);
      await tester.tap(find.byTooltip('Share'));
      await tester.pumpAndSettle();
      expect(find.text(noLinkWhilePausedWords('Gardeners')), findsOneWidget);
      expect(app.codesFor, isEmpty);
      expect(shared, isEmpty);
    });

    testWidgets("goes for a reply of hers and of somebody else's", (
      tester,
    ) async {
      node.notes!.linked('gardeners');
      await thread(tester);
      await tester.tap(find.byTooltip('More about Jo'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Share'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('More about your reply'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Share'));
      await tester.pumpAndSettle();
      expect(app.codesFor, [
        ('gardeners', 'tomatoes', 'a'),
        ('gardeners', 'tomatoes', 'b'),
      ]);
      expect(
        shared.first,
        startsWith('“Mine are still green”\nA reply in Gardeners, on'),
      );
      expect(shared.first, isNot(contains('Jo')));
    });

    testWidgets('a page about one reply shares that one', (tester) async {
      node.notes!.linked('gardeners');
      await thread(tester, under: 'c');
      await tester.tap(find.byTooltip('Share'));
      await tester.pumpAndSettle();
      expect(app.codesFor, [('gardeners', 'tomatoes', 'c')]);
      expect(shared.single, startsWith('“Linked words”\nA reply in'));
    });

    testWidgets('goes for a community, and not with her node away', (
      tester,
    ) async {
      node.notes!.linked('gardeners');
      phoneSized(tester);
      await tester.pumpWidget(
        MaterialApp(
          home: CommunityScreen(node: node, id: 'gardeners', name: 'Gardeners'),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Share'));
      await tester.pumpAndSettle();
      expect(app.codesFor, [('gardeners', null, null)]);
      expect(
        shared.single,
        startsWith('Gardeners is a community on Open Social P2P. To look at'),
      );
      node.reachability = Reachability.offline;
      // ignore: invalid_use_of_protected_member, invalid_use_of_visible_for_testing_member
      node.notifyListeners();
      await tester.pump();
      expect(
        tester
            .widget<IconButton>(
              find.ancestor(
                of: find.byIcon(Icons.share_outlined),
                matching: find.byType(IconButton),
              ),
            )
            .onPressed,
        null,
      );
    });
  });
}
