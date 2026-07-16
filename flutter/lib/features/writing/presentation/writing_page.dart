import 'package:flutter/material.dart';

import '../../cloud_consent/domain/cloud_consent.dart';
import '../../cloud_consent/presentation/cloud_submission_panel.dart';
import 'writing_canvas.dart';

class WritingPage extends StatefulWidget {
  const WritingPage({super.key});

  @override
  State<WritingPage> createState() => _WritingPageState();
}

class _WritingPageState extends State<WritingPage> {
  CloudConsent _cloudConsent = CloudConsent.notGranted;

  Future<void> _requestCloudConsent() async {
    final hasConfirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('允许云端处理本页？'),
        content: const Text(
          '启用后，未来可将当前手写页发送到你配置的云端模型以生成回复。'
          '同意只保留在当前页面，且可随时撤回。当前版本尚未接入云端，'
          '不会上传任何内容。',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialogContext, false),
            child: const Text('暂不启用'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(dialogContext, true),
            child: const Text('我同意上传本页'),
          ),
        ],
      ),
    );

    if (!mounted || hasConfirmed != true) return;
    setState(() => _cloudConsent = CloudConsent.granted);
  }

  void _revokeCloudConsent() {
    setState(() => _cloudConsent = CloudConsent.notGranted);
  }

  void _showSubmissionNotReady() {
    ScaffoldMessenger.of(context).showSnackBar(
      const SnackBar(
        content: Text('已获得本页同意，但云端提交尚未接入；未上传任何内容。'),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: const Text('ThinkPause'),
        actions: [
          TextButton.icon(
            onPressed: () {},
            icon: const Icon(Icons.book_outlined),
            label: const Text('日记库'),
          ),
          TextButton.icon(
            onPressed: () {},
            icon: const Icon(Icons.settings_outlined),
            label: const Text('设置'),
          ),
        ],
      ),
      body: Column(
        children: [
          const Expanded(child: WritingCanvas(strokes: [])),
          CloudSubmissionPanel(
            consent: _cloudConsent,
            onRequestConsent: _requestCloudConsent,
            onRevokeConsent: _revokeCloudConsent,
            onSubmit: _cloudConsent.allowsSubmission
                ? _showSubmissionNotReady
                : null,
          ),
        ],
      ),
    );
  }
}
