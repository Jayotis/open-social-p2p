import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:share_plus/share_plus.dart';

import '../format.dart';
import '../node.dart';
import '../widgets/sky_bar.dart';

/// Advanced details (ADR 0031 §2): how this phone reaches your node and how
/// the node is doing, in the protocol's own words. The only screen where
/// they appear; everything else uses plain words.
class AdvancedScreen extends StatefulWidget {
  const AdvancedScreen({super.key, required this.node});

  final HomeNode node;

  @override
  State<AdvancedScreen> createState() => _AdvancedScreenState();
}

class _AdvancedScreenState extends State<AdvancedScreen> {
  @override
  void initState() {
    super.initState();
    widget.node.checkStatus();
    widget.node.loadHideList();
  }

  Future<void> _change(Future<void> Function() change) async {
    final messenger = ScaffoldMessenger.of(context);
    try {
      await change();
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text(describeError(e))));
    }
  }

  Future<void> _forget() async {
    final go = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Forget your node?'),
        content: const Text(
          'This phone stops talking to your node and deletes the saved feed. '
          'To revoke its access completely, also run `osp unpair` on the node.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Forget'),
          ),
        ],
      ),
    );
    if (go != true) return;
    await widget.node.forget();
    if (mounted) Navigator.of(context).popUntil((route) => route.isFirst);
  }

  Future<void> _copyReport() async {
    final messenger = ScaffoldMessenger.of(context);
    await Clipboard.setData(ClipboardData(text: bugReport(widget.node)));
    messenger.showSnackBar(
      const SnackBar(
        content: Text(
          'Copied, without addresses. Paste it into your bug report.',
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final node = widget.node;
    return Scaffold(
      appBar: SkyBar(
        AppBar(
          title: const Text('Advanced details'),
          actions: [
            IconButton(
              tooltip: 'Copy details for a bug report',
              onPressed: _copyReport,
              icon: const Icon(Icons.bug_report_outlined),
            ),
            IconButton(
              onPressed: node.checkStatus,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
      ),
      body: ListenableBuilder(
        listenable: node,
        builder: (context, _) {
          final s = node.status;
          final online = node.reachability == Reachability.online;
          final path = switch (s?.path) {
            'direct' => 'Direct',
            'relay' => 'Through a relay',
            _ => 'Not connected',
          };
          return ListView(
            children: [
              _Section('Connection'),
              _Row('Reachable', online ? 'Yes' : 'No'),
              if (!online && node.lastError != null)
                _Row('Why', node.lastError!),
              if (node.lastContact != null)
                _Row('Last reached', formatAgo(node.lastContact!)),
              if (online && s != null) ...[
                _Row(
                  'Path',
                  '$path${s.rttMs != null ? ', ${s.rttMs} ms' : ''}',
                ),
                if (s.path == 'relay')
                  const _Note(
                    'Relays pass encrypted traffic between your phone and your node when '
                    "they can't connect directly. The relay sees both addresses, not the content.",
                  ),
              ],
              _Row(
                'Phone network',
                node.onMobileData ? 'Mobile data' : 'Wi-Fi or other',
              ),
              if (s != null) ...[
                _Section('Your node'),
                _Row('Owner', s.name),
                _Row(
                  'Health',
                  s.problems.isEmpty
                      ? 'No problems'
                      : '${s.problems.length} problem(s)',
                ),
                for (final p in s.problems) _Note('• $p'),
                _Row('Version', s.version),
                _Row('Running for', formatUptime(s.uptimeSecs)),
                _Row('Relay', s.relayConnected ? 'Connected' : 'Not connected'),
                _Row('Following', '${s.follows}'),
                _Row('Followers', '${s.followers}'),
                _Row('Paired devices', '${s.devices}'),
                if (s.diskFreeBytes != null)
                  _Row('Free disk space', formatBytes(s.diskFreeBytes!)),
              ],
              if (node.hideList case final h?) ...[
                _Section('Hide list'),
                SwitchListTile(
                  title: const Text("Use the project's hide list"),
                  value: h.inUse,
                  onChanged: h.hasKey
                      ? (on) => _change(() => node.setHideList(on))
                      : null,
                ),
                if (!h.inUse)
                  _Note(
                    "The project's list isn't applied: what it holds can "
                    'show here, and your node fetches and passes it on.',
                  )
                else ...[
                  if (h.number case final n?)
                    _Row(
                      'List',
                      'Number $n, ${h.entries ?? 0} entries, signed '
                          '${h.signed ?? '?'}',
                    )
                  else
                    _Row('List', 'Not fetched yet: it comes once a day'),
                  if (DateTime.tryParse(h.fetched ?? '') case final at?)
                    _Row('Fetched', formatAgo(at)),
                  _Row(
                    'Checked here',
                    h.checked
                        ? "Yes: this app checked the project's signature"
                        : 'No: not signed with the key this app knows',
                  ),
                ],
                for (final e in h.exceptions)
                  ListTile(
                    title: Text(e.name),
                    subtitle: const Text('Their posts are shown anyway'),
                    trailing: TextButton(
                      onPressed: () =>
                          _change(() => node.hideException(e.identity, false)),
                      child: const Text('Hide again'),
                    ),
                  ),
              ],
              _Section('Front Page'),
              SwitchListTile(
                title: const Text('Show the Front Page'),
                subtitle: const Text(
                  'Unfinished. Posts and talk in the communities you '
                  'subscribe to, and groups your node notices forming around '
                  '@- tags. Activity then tells of your communities too.',
                ),
                value: node.frontPage,
                onChanged: (on) => setState(() => node.setFrontPage(on)),
              ),
              _Section('This phone'),
              _Row('Device ID', '${node.app.deviceId().substring(0, 10)}…'),
              if (node.paired != null) ...[
                _Row('Paired with', "${node.paired!.name}'s node"),
                if (DateTime.tryParse(node.paired!.paired) case final at?)
                  _Row('Paired', formatAgo(at)),
              ],
              Padding(
                padding: const EdgeInsets.all(16),
                child: OutlinedButton(
                  onPressed: _forget,
                  child: const Text('Forget this node'),
                ),
              ),
              _LogView(node: node),
            ],
          );
        },
      ),
    );
  }
}

/// The node's state for a bug report, with addresses and long IDs removed
/// ([scrubAddresses]), so it can be pasted into a public issue.
String bugReport(HomeNode node) {
  final s = node.status;
  final lines = [
    'Reachable: ${node.reachability.name}',
    if (node.lastError != null) 'Last error: ${node.lastError}',
    if (node.lastContact != null)
      'Last reached: ${formatAgo(node.lastContact!)}',
    'Phone network: ${node.onMobileData ? 'mobile data' : 'Wi-Fi or other'}',
    'Phone: ${Platform.operatingSystem} ${Platform.operatingSystemVersion}',
    if (s != null) ...[
      'Node version: ${s.version}',
      'Running for: ${formatUptime(s.uptimeSecs)}',
      'Path: ${s.path}${s.rttMs != null ? ', ${s.rttMs} ms' : ''}',
      'Relay: ${s.relayConnected ? 'connected' : 'not connected'}',
      'Over Tor: ${s.overTor ? 'yes' : 'no'}',
      'Following: ${s.follows}, followers: ${s.followers}',
      'Paired devices: ${s.devices}',
      if (s.diskFreeBytes != null)
        'Free disk: ${formatBytes(s.diskFreeBytes!)}',
      for (final p in s.problems) 'Problem: $p',
    ],
  ];
  return scrubAddresses(lines.join('\n'));
}

class _Section extends StatelessWidget {
  const _Section(this.title);

  final String title;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 24, 16, 8),
      child: Text(title, style: Theme.of(context).textTheme.titleMedium),
    );
  }
}

class _Row extends StatelessWidget {
  const _Row(this.label, this.value);

  final String label;
  final String value;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 130,
            child: Text(label, style: Theme.of(context).textTheme.bodySmall),
          ),
          Expanded(child: SelectableText(value)),
        ],
      ),
    );
  }
}

class _Note extends StatelessWidget {
  const _Note(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 2, 16, 6),
      child: Text(text, style: Theme.of(context).textTheme.bodySmall),
    );
  }
}

/// The app's own log, for reporting problems without a computer attached.
class _LogView extends StatelessWidget {
  const _LogView({required this.node});

  final HomeNode node;

  @override
  Widget build(BuildContext context) {
    return ExpansionTile(
      title: const Text('Diagnostics log'),
      children: [
        Builder(
          builder: (context) {
            final log = node.app.recentLog(lines: 200);
            return Column(
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  children: [
                    TextButton.icon(
                      onPressed: () =>
                          Clipboard.setData(ClipboardData(text: log)),
                      icon: const Icon(Icons.copy),
                      label: const Text('Copy'),
                    ),
                    // The whole file, not just what's shown, by mail say.
                    TextButton.icon(
                      onPressed: log.isEmpty
                          ? null
                          : () => SharePlus.instance.share(
                              ShareParams(
                                files: [XFile(node.app.logFile())],
                                fileNameOverrides: ['osp-app-log.txt'],
                              ),
                            ),
                      icon: const Icon(Icons.ios_share),
                      label: const Text('Share'),
                    ),
                  ],
                ),
                Padding(
                  padding: const EdgeInsets.all(12),
                  child: SelectableText(
                    log.isEmpty ? '(empty)' : log,
                    style: const TextStyle(
                      fontFamily: 'monospace',
                      fontSize: 11,
                    ),
                  ),
                ),
              ],
            );
          },
        ),
      ],
    );
  }
}
