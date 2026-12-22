// The scenes of main.rs, built with Dear ImGui.

#include "imgui.h"
#include "imgui_internal.h"
#include <stdio.h>

extern "C" void imgui_init()
{
    ImGui::CreateContext();
    ImGuiIO& io = ImGui::GetIO();
    io.DisplaySize = ImVec2(1600, 1000);
    io.IniFilename = NULL;
    io.BackendFlags |= ImGuiBackendFlags_RendererHasVtxOffset | ImGuiBackendFlags_RendererHasTextures;
}

static void Widgets()
{
    static bool checked = true;
    static int choice = 0;
    ImGui::SetNextWindowPos(ImVec2(10, 10));
    ImGui::SetNextWindowSize(ImVec2(1500, 980));
    ImGui::Begin("Widgets");
    for (int i = 0; i < 30; i++)
    {
        ImGui::PushID(i);
        ImGui::Text("Row");
        ImGui::SameLine();
        ImGui::Button("Button");
        ImGui::SameLine();
        ImGui::Checkbox("Checkbox", &checked);
        ImGui::SameLine();
        ImGui::RadioButton("One", &choice, 0);
        ImGui::SameLine();
        ImGui::RadioButton("Two", &choice, 1);
        ImGui::SameLine();
        ImGui::ProgressBar(0.4f, ImVec2(200, 0), "");
        ImGui::SameLine();
        ImGui::SmallButton("Small");
        ImGui::PopID();
    }
    ImGui::End();
}

static void Windows()
{
    char name[32];
    for (int i = 0; i < 100; i++)
    {
        snprintf(name, sizeof(name), "Window %d", i);
        ImGui::SetNextWindowPos(ImVec2(10.0f + (i % 10) * 158, 10.0f + (i / 10) * 98));
        ImGui::SetNextWindowSize(ImVec2(150, 90));
        ImGui::Begin(name);
        ImGui::Text("Text");
        ImGui::Button("Button");
        ImGui::End();
    }
}

static void Clipped()
{
    ImGui::SetNextWindowPos(ImVec2(10, 10));
    ImGui::SetNextWindowSize(ImVec2(400, 900));
    ImGui::Begin("Clipped");
    for (int i = 0; i < 5000; i++)
    {
        ImGui::PushID(i);
        ImGui::Button("Button");
        ImGui::PopID();
    }
    ImGui::End();
}

static void Text()
{
    ImGui::SetNextWindowPos(ImVec2(10, 10));
    ImGui::SetNextWindowSize(ImVec2(1500, 980));
    ImGui::Begin("Text");
    for (int i = 0; i < 45; i++)
        ImGui::Text("%04d: The quick brown fox jumps over the lazy dog, and then it does so once more, just to be sure of it.", i);
    ImGui::End();
}

static void Values()
{
    static float value = 0.4f, vector[3] = { 0.1f, 0.5f, 0.9f };
    static char text[64] = "Some text";
    static int choice = 1;
    ImGui::SetNextWindowPos(ImVec2(10, 10));
    ImGui::SetNextWindowSize(ImVec2(1500, 980));
    ImGui::Begin("Values");
    ImGui::PushItemWidth(180);
    for (int i = 0; i < 35; i++)
    {
        ImGui::PushID(i);
        ImGui::SliderFloat("Slider", &value, 0.0f, 1.0f);
        ImGui::SameLine();
        ImGui::DragFloat3("Drag", vector);
        ImGui::SameLine();
        ImGui::InputText("Text", text, sizeof(text));
        ImGui::SameLine();
        ImGui::Combo("Combo", &choice, "One\0Two\0");
        ImGui::SameLine();
        ImGui::Selectable("Selectable", i % 3 == 0, 0, ImVec2(80, 0));
        ImGui::SameLine();
        if (ImGui::TreeNode("Tree"))
            ImGui::TreePop();
        ImGui::PopID();
    }
    ImGui::PopItemWidth();
    ImGui::End();
}

static void Table()
{
    ImGui::SetNextWindowPos(ImVec2(10, 10));
    ImGui::SetNextWindowSize(ImVec2(1500, 980));
    ImGui::Begin("Table");
    const ImGuiTableFlags flags = ImGuiTableFlags_Borders | ImGuiTableFlags_RowBg | ImGuiTableFlags_Resizable
        | ImGuiTableFlags_Reorderable | ImGuiTableFlags_Hideable | ImGuiTableFlags_ScrollY;
    if (ImGui::BeginTable("table", 10, flags))
    {
        static const char* names[10] = { "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten" };
        ImGui::TableSetupScrollFreeze(0, 1);
        for (int i = 0; i < 10; i++)
            ImGui::TableSetupColumn(names[i]);
        ImGui::TableHeadersRow();
        ImGuiListClipper clipper;
        clipper.Begin(100000);
        while (clipper.Step())
            for (int row = clipper.DisplayStart; row < clipper.DisplayEnd; row++)
                for (int column = 0; column < 10; column++)
                {
                    ImGui::TableNextColumn();
                    ImGui::Text("Cell %d,%d", column, row);
                }
        ImGui::EndTable();
    }
    ImGui::End();
}

// 48 windows, three to a place.
static void Docked()
{
    ImGuiID space = ImHashStr("Docked");
    char name[32];
    if (ImGui::DockBuilderGetNode(space) == NULL)
    {
        ImGui::DockBuilderAddNode(space, ImGuiDockNodeFlags_DockSpace);
        ImGui::DockBuilderSetNodeSize(space, ImVec2(1600, 1000));
        ImGuiID rest = space;
        for (int column = 0; column < 4; column++)
        {
            ImGuiID area = rest;
            if (column < 3)
                area = ImGui::DockBuilderSplitNode(rest, ImGuiDir_Left, 1.0f / (4 - column), NULL, &rest);
            for (int row = 0; row < 4; row++)
            {
                ImGuiID place = area;
                if (row < 3)
                    place = ImGui::DockBuilderSplitNode(area, ImGuiDir_Up, 1.0f / (4 - row), NULL, &area);
                for (int tab = 0; tab < 3; tab++)
                {
                    snprintf(name, sizeof(name), "Docked %d", (column * 4 + row) * 3 + tab);
                    ImGui::DockBuilderDockWindow(name, place);
                }
            }
        }
        ImGui::DockBuilderFinish(space);
    }
    ImGui::DockSpaceOverViewport(space);
    for (int i = 0; i < 48; i++)
    {
        snprintf(name, sizeof(name), "Docked %d", i);
        if (ImGui::Begin(name))
        {
            ImGui::Text("Text");
            ImGui::Button("Button");
        }
        ImGui::End();
    }
}

// A long list of properties, of which most are out of sight.
static void Properties()
{
    static float vector[3] = { 0.1f, 0.5f, 0.9f };
    ImGui::SetNextWindowPos(ImVec2(10, 10));
    ImGui::SetNextWindowSize(ImVec2(400, 900));
    ImGui::Begin("Properties");
    for (int i = 0; i < 500; i++)
    {
        ImGui::PushID(i);
        ImGui::DragFloat3("Position", vector);
        ImGui::PopID();
    }
    ImGui::End();
}

extern "C" void imgui_frame(int scene, int* vertices, int* commands)
{
    ImGuiIO& io = ImGui::GetIO();
    io.DeltaTime = 1.0f / 60.0f;
    // It is always on in ur-gui, and costs hardly anything while nothing is docked.
    io.ConfigFlags |= ImGuiConfigFlags_DockingEnable;
    ImGui::NewFrame();
    switch (scene)
    {
    case 0: Widgets(); break;
    case 1: Windows(); break;
    case 2: Clipped(); break;
    case 3: Text(); break;
    case 4: Values(); break;
    case 5: Table(); break;
    case 6: Docked(); break;
    case 7: Properties(); break;
    }
    ImGui::Render();
    ImDrawData* data = ImGui::GetDrawData();
    if (data->Textures != NULL)
        for (ImTextureData* tex : *data->Textures)
        {
            if (tex->Status == ImTextureStatus_WantDestroy)
            {
                tex->SetTexID(ImTextureID_Invalid);
                tex->SetStatus(ImTextureStatus_Destroyed);
            }
            else if (tex->Status != ImTextureStatus_OK)
            {
                tex->SetTexID((ImTextureID)1);
                tex->SetStatus(ImTextureStatus_OK);
            }
        }
    *vertices = data->TotalVtxCount;
    *commands = 0;
    for (ImDrawList* list : data->CmdLists)
        *commands += list->CmdBuffer.Size;
}
