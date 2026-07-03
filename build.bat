@echo off
chcp 65001 >nul 2>&1
title Personal OS v1.1 Build
setlocal enabledelayedexpansion

::: ============================================================
::: Personal OS v1.1 — 一键构建脚本
::: 用法：双击 build.bat（项目根目录），等待编译完成即可
::: 首次编译 5-15 分钟，后续 1-2 分钟（缓存命中）
::: 产物：Personal OS.exe（可直接运行）
::: ============================================================

::: 获取脚本所在目录（自动带末尾反斜杠）
set "PROJECT_DIR=%~dp0"
set STEP=0
set FAIL=0

echo.
echo  Personal OS v1.1 构建
echo ═══════════════════════════════════════════
echo.
echo  项目路径: %PROJECT_DIR%
echo.
echo  编译步骤：
echo    1/3 安装依赖 ^& Tauri 构建 (npx tauri build)  ~1-10分钟
echo    2/3 验证产物
echo    3/3 复制到根目录
echo.
echo  ! 构建过程最耗时，请耐心等待编译完成，不要关闭窗口
echo.
pause

::: ═══════════════════════════════════════════════
call :step "1/3 Tauri 构建（前端 + Rust 编译）"

cd /d "%PROJECT_DIR%"

::: npm install if needed
if not exist node_modules (
    echo   正在安装前端依赖（首次需要下载）...
    echo.
    call npm install
    if errorlevel 1 (
        echo.
        echo   [FAIL] npm install 失败
        pause
        exit /b 1
    )
    echo.
)

::: 使用 tauri build --no-bundle 自动执行 beforeBuildCommand (npm run build)
::: 然后编译 Rust release，正确嵌入前端资源
call npx tauri build --no-bundle
if errorlevel 1 (
    echo.
    echo   [FAIL] Tauri 构建失败！
    echo.
    echo   可能的原因：
    echo     1. 缺少 Visual Studio C++ 工具链
    echo        winget install --id Microsoft.VisualStudio.2022.BuildTools
    echo        安装后选择「使用 C++ 的桌面开发」工作负载
    echo     2. Rust 未安装: https://rustup.rs
    echo     3. WebView2 运行时缺失（Windows 10 用户）
    echo.
    pause
    exit /b 1
)
echo   通过

::: ═══════════════════════════════════════════════
call :step "2/3 验证产物"

set "EXE_SRC=%PROJECT_DIR%src-tauri\target\release\personal-os.exe"
if not exist "%EXE_SRC%" (
    echo   [FAIL] 未找到 personal-os.exe
    set FAIL=1
    goto :end
)

for %%A in ("%EXE_SRC%") do set EXE_SIZE=%%~zA
set /a EXE_MB=EXE_SIZE/1048576
echo   personal-os.exe  %EXE_MB% MB
echo   通过

::: ═══════════════════════════════════════════════
call :step "3/3 复制到根目录"

copy /Y "%EXE_SRC%" "%PROJECT_DIR%Personal OS.exe" >nul
if exist "%PROJECT_DIR%Personal OS.exe" (
    echo    %PROJECT_DIR%Personal OS.exe
    echo   通过
)

::: ═══════════════════════════════════════════════
:end
echo.
echo ═══════════════════════════════════════════════
if %FAIL%==0 (
    echo  构建成功！
    echo.
    echo  产物: %PROJECT_DIR%Personal OS.exe
    echo.
    echo  双击 Personal OS.exe 直接运行
) else (
    echo  构建失败，请检查上方错误信息
)
echo ═══════════════════════════════════════════════
echo.
pause
exit /b %FAIL%

:step
set /a STEP+=1
echo.
echo [%STEP%/3] %~1
exit /b 0
