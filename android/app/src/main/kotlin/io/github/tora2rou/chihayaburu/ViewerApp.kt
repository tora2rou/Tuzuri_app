package io.github.tora2rou.chihayaburu

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/** アプリの画面全体。文書を開いていればその表示、なければ「開く」ボタンを出す。 */
@Composable
fun ViewerApp(viewModel: ViewerViewModel) {
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) viewModel.open(uri)
    }
    val openPicker = { picker.launch(arrayOf("application/pdf")) }

    when (val state = viewModel.state) {
        // 文書が変わったら、スクロール位置や倍率を作り直す。
        is ViewerState.Loaded -> key(state.id) { DocumentScreen(state, openPicker) }
        else -> StartScreen(state, openPicker)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun StartScreen(state: ViewerState, onOpen: () -> Unit) {
    Scaffold(
        topBar = { TopAppBar(title = { Text(stringResource(R.string.app_name)) }) },
    ) { padding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(24.dp),
            contentAlignment = Alignment.Center,
        ) {
            if (state is ViewerState.Loading) {
                CircularProgressIndicator()
            } else {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    if (state is ViewerState.Failed) {
                        Text(
                            text = stringResource(R.string.open_failed),
                            style = MaterialTheme.typography.titleMedium,
                            color = MaterialTheme.colorScheme.error,
                        )
                        Text(text = state.message, textAlign = TextAlign.Center)
                    } else {
                        Text(stringResource(R.string.empty_message))
                    }
                    Button(onClick = onOpen) {
                        Text(stringResource(R.string.open_pdf))
                    }
                }
            }
        }
    }
}
